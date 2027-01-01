//! A hub as its planners see it: the ground it claims, its zones, and
//! what stands where. Nothing here knows who the players are, how a hub is
//! kept or what the ground is like; the server holds hubs and asks these
//! rules what a change would do.
//!
//! A hub is planned for a number of residents and claims ground out to
//! the wall that number takes ([`wall_for`]); its wall is the tightest
//! outline round that claim, [`PAST`] tiles out. Its ground is what is
//! walked to from its hearth inside that outline, so it stops at a cliff,
//! and there the cliff is its wall ([`Laid`]). A zone is a centre: a
//! tile lies in the zone whose centre is nearest, and a thing is built in
//! its own zone as near that centre as it fits. Every building starts on
//! one tile and is upgraded through the footprints of [`SIZES`], and no
//! two things stand nearer than [`SPACE`].
//!
//! A hub's paths are a tree from its hearth: one to the way in through
//! its wall, and one to the front of every building, the tile it is
//! entered from, which its model says. A path runs a tile clear of the
//! buildings it passes, and only its last tile comes to a building's
//! front. A building is raised a tile back from a path where one has
//! room for it, and a path branches to it only where none has
//! ([`Hub::pathed`]).
//!
//! Every change is asked for as an [`Outcome`]: the hub as it would be,
//! and what was built, moved and taken down to make it so. Nothing here
//! changes a hub in place.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet, VecDeque};
use std::sync::OnceLock;

use common::building::{self, Fixture};
use qrz::outline::{apart, corners, edge, enclosed, flat, girth, longer, Point};

/// A tile, as `(q, r)`.
pub type Tile = (i32, i32);

/// How far apart the nearest tiles of two things stand, in tile widths.
pub const SPACE: f64 = 3.0;

/// How far past its claim a hub's wall stands, in tiles.
pub const PAST: f64 = 3.0;

/// How many tiles longer a path is laid to pass a tile clear of a
/// building than to pass beside it.
pub const CLEAR: u64 = 3;

/// How many stakes past the wall its residents hold a hub defends: the
/// same for every hub, so more of a small hub's wall than a large one's.
pub const FORGIVEN: usize = 5;

/// How the wall a hub is planned to grows with its residents: a camp's
/// wall, times how many camps' worth of residents to this power.
pub const POWER: f64 = 0.42;

/// How many residents a camp is planned for.
pub const CAMP: u32 = 2;

/// The most residents a hub is planned for: the thousand players whose
/// influence is whole (`Setting::InfluencePlayers`), and a settler for each.
pub const MOST: u32 = 2000;

/// The tiles a building stands on at each level.
pub const SIZES: [usize; 5] = [1, 3, 4, 6, 7];

/// How many a home houses at each level.
pub const HOUSES: [u32; 5] = [1, 4, 8, 16, 24];

const EPS: f64 = 1e-6;

/// A zone of a hub, in the order they come to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Zone {
    /// The hearth, and what a hub is run from.
    Logistics,
    Residential,
    Market,
    Crafting,
    Farming,
    Plaza,
}

impl Zone {
    pub const ALL: [Zone; 6] = [Zone::Logistics, Zone::Residential, Zone::Market, Zone::Crafting, Zone::Farming, Zone::Plaza];

    /// How many residents a hub is planned for before it has this zone.
    pub fn from(self) -> u32 {
        match self {
            Zone::Logistics => 0,
            Zone::Residential => 1,
            Zone::Market => 10,
            Zone::Crafting => 40,
            Zone::Farming => 100,
            Zone::Plaza => 250,
        }
    }

    /// The number a store keeps it by, given once.
    pub fn id(self) -> u32 {
        match self {
            Zone::Logistics => 1,
            Zone::Residential => 2,
            Zone::Market => 3,
            Zone::Crafting => 4,
            Zone::Farming => 5,
            Zone::Plaza => 6,
        }
    }

    /// What is kept as `id`, or none where the game no longer has it.
    pub fn kept_as(id: u32) -> Option<Zone> {
        Self::ALL.into_iter().find(|zone| zone.id() == id)
    }
}

/// What a thing of a hub is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum What {
    /// The fireplace a hub is founded on. It is the logistics zone's
    /// centre, and is neither upgraded nor taken down.
    Hearth,
    /// The hitching post: a hub takes settlers once one stands.
    Post,
    Wagon,
    /// The store, which holds more at each level.
    Store,
    Home,
    Market,
    Crafting,
    Farming,
}

impl What {
    pub const ALL: [What; 8] = [What::Hearth, What::Post, What::Wagon, What::Store, What::Home, What::Market, What::Crafting, What::Farming];

    /// The zone it is built in.
    pub fn zone(self) -> Zone {
        match self {
            What::Hearth | What::Post | What::Wagon | What::Store => Zone::Logistics,
            What::Home => Zone::Residential,
            What::Market => Zone::Market,
            What::Crafting => Zone::Crafting,
            What::Farming => Zone::Farming,
        }
    }

    /// The number a store keeps it by, given once.
    pub fn id(self) -> u32 {
        match self {
            What::Hearth => 1,
            What::Post => 2,
            What::Wagon => 3,
            What::Home => 4,
            What::Store => 5,
            What::Market => 6,
            What::Crafting => 7,
            What::Farming => 8,
        }
    }

    /// What is kept as `id`, or none where the game no longer has it.
    pub fn kept_as(id: u32) -> Option<What> {
        Self::ALL.into_iter().find(|what| what.id() == id)
    }
}

/// A thing of a hub by what it is and how far it is upgraded. A hearth
/// has no level; a building's runs from 1 to as many as [`SIZES`] has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Kind {
    pub what: What,
    pub level: u8,
}

impl Kind {
    pub const HEARTH: Kind = Kind { what: What::Hearth, level: 0 };

    /// `what` as it is first raised.
    pub fn first(what: What) -> Kind {
        Kind { what, level: if what == What::Hearth { 0 } else { 1 } }
    }

    /// Whether it is a building: a thing with a level, raised, upgraded
    /// and taken down as any other.
    pub fn building(self) -> bool {
        self.level > 0
    }

    /// How many tiles it stands on.
    pub fn size(self) -> usize {
        SIZES[(self.level.max(1) - 1) as usize]
    }

    /// How many it houses.
    pub fn houses(self) -> u32 {
        if self.what == What::Home { HOUSES[(self.level - 1) as usize] } else { 0 }
    }

    /// What it is upgraded to, or none at the last level.
    pub fn next(self) -> Option<Kind> {
        (self.building() && (self.level as usize) < SIZES.len()).then(|| Kind { level: self.level + 1, ..self })
    }

    /// What stands for it on the ground, where a model is made for it.
    /// Unbuilt: a home of the last level, any other building past its
    /// first, and a market's, a workshop's and a farm's have none.
    pub fn fixture(self) -> Option<Fixture> {
        match (self.what, self.level) {
            (What::Home, 1) => Some(Fixture::Tent),
            (What::Home, 2) => Some(Fixture::Pavilion),
            (What::Home, 3) => Some(Fixture::House),
            (What::Home, 4) => Some(Fixture::Tenement),
            (What::Post, 1) => Some(Fixture::Post),
            (What::Wagon, 1) => Some(Fixture::Wagon),
            (What::Store, 1) => Some(Fixture::Storehouse),
            _ => None,
        }
    }

    /// The tile it is entered from standing on `first`, before it is
    /// turned, about that tile: what the model that stands there says
    /// (`Fixture::door`, by `building::variation`), and for one with no
    /// model yet, a tile before its footprint.
    fn door(self, first: Tile) -> Tile {
        match (self.fixture(), self.size()) {
            (Some(fixture), _) => fixture.door(building::variation(first)),
            (None, 6) => (1, -1),
            (None, 7) => (1, -2),
            (None, _) => (0, -1),
        }
    }

    /// What it is downgraded to, or none from the first level.
    pub fn before(self) -> Option<Kind> {
        (self.level > 1).then(|| Kind { level: self.level - 1, ..self })
    }
}

/// A thing standing in a hub: the tiles it stands on, and who lives in
/// it where it is a home.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Its own number in its hub, kept through every change to it.
    pub id: u32,
    pub kind: Kind,
    pub tiles: Vec<Tile>,
    pub players: u32,
    pub settlers: u32,
    /// The tile it is entered from, as it lies ([`doors`]).
    /// None for a hearth, and for a building kept from before buildings
    /// had one, until the ground says which way it stands
    /// ([`Hub::fronted`]).
    pub front: Option<Tile>,
}

impl Item {
    fn lived(&self) -> u32 {
        self.players + self.settlers
    }

    /// The tile that holds it on the ground, by which a home is lived in.
    pub fn holder(&self) -> Tile {
        self.kind.fixture().and_then(|fixture| fixture.lies(&self.tiles, self.front)).map_or(self.tiles[0], |(first, _)| first)
    }
}

/// A hub: how many residents it is planned for, its zones' centres, what
/// stands in it, and the ground it claims and has nothing on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hub {
    pub wants: u32,
    pub zones: BTreeMap<Zone, Tile>,
    pub items: Vec<Item>,
    pub open: BTreeSet<Tile>,
    /// The number the next thing raised in it takes.
    pub next: u32,
    /// The tiles nothing is planned on, as the ground lies: a tree, a
    /// boulder, water, a cliff's edge. What holds the hub says which
    /// (`Hubs::survey`); the rules only plan round them.
    pub barred: BTreeSet<Tile>,
    /// Each pair of tiles side by side with a cliff between them, the
    /// lesser first ([`cliffs`]): nothing is planned on both of a pair, and
    /// its ground stops there where no way round is inside its wall.
    pub cliffs: BTreeMap<(Tile, Tile), Cliff>,
    /// Its paths: each tile of one, with the next tile toward the hearth
    /// ([`Hub::pathed`]).
    pub paths: BTreeMap<Tile, Tile>,
    /// The way in through its wall, as what holds the hub last placed it
    /// (`Hubs::way`): where the path out of it ends.
    pub gate: Option<Tile>,
}

/// A cliff between two tiles side by side: a step no walker takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Cliff {
    /// Something wild gets over it, up, down or across: a hub that stops at
    /// it drives stakes along it.
    Climbed,
    /// Nothing wild does: it is wall of itself.
    Sheer,
}

/// The cliffs between `tiles`, each at the level `level` says, by the pair
/// of tiles either side, the lesser first: sheer where they stand more than
/// `most` levels apart, which is what anything wild climbs. None beside a
/// tile it says nothing of.
pub fn cliffs(tiles: impl IntoIterator<Item = Tile>, level: impl Fn(Tile) -> Option<i32>, most: i32) -> BTreeMap<(Tile, Tile), Cliff> {
    let mut all = BTreeMap::new();
    for tile in tiles {
        let Some(here) = level(tile) else { continue };
        // Each pair once, from one side of it
        for (q, r) in [(1, 0), (0, 1), (-1, 1)] {
            let other = (tile.0 + q, tile.1 + r);
            let Some(there) = level(other).filter(|&there| !common::grid::walked(here, there)) else { continue };
            // A gap a tile wide is leapt: what lies straight on past the lower of the two stands about as high as the higher
            let (high, low, past) = if here > there { (here, there, (other.0 + q, other.1 + r)) } else { (there, here, (tile.0 - q, tile.1 - r)) };
            let leapt = level(past).is_some_and(|past| !common::grid::walked(past, low) && past > low && (past - high).abs() <= most);
            all.insert((tile.min(other), tile.max(other)), if leapt || high - low <= most { Cliff::Climbed } else { Cliff::Sheer });
        }
    }
    all
}

/// A way a building lies: the tiles it stands on, sorted, and the tile
/// it is entered from.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Seat {
    pub tiles: Vec<Tile>,
    pub door: Tile,
}

/// A thing moved by a change, from the tiles it stood on to those it
/// stands on after.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub id: u32,
    pub kind: Kind,
    pub from: Vec<Tile>,
    pub to: Vec<Tile>,
}

/// What a change would do: the hub after it, and what it raised or
/// upgraded, moved and took down, by the numbers they had before it.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub hub: Hub,
    pub built: Vec<u32>,
    pub moved: Vec<Moved>,
    pub razed: Vec<u32>,
}

impl Outcome {
    /// The home the people of home `id` live in after it: that one while
    /// it stands, and the one built that took it in where it does not.
    pub fn lives(&self, id: u32) -> Option<&Item> {
        let home = |id: u32| self.hub.item(id).filter(|item| item.kind.houses() > 0);
        home(id).or_else(|| self.built.iter().find_map(|&id| home(id)))
    }
}

/// How a hub's claim lies on the ground.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lie {
    /// Every tile inside the wall and of it, in `q` then `r` order.
    pub ground: Vec<Tile>,
    /// The tiles of that ground with a neighbour off it.
    pub rim: Vec<Tile>,
    /// Those of the rim that stakes or the way in stand on: all of it but
    /// where nothing but a sheer cliff parts it from what lies off it.
    pub wall: Vec<Tile>,
    /// The tile of the wall the fewest steps from the hearth over ground
    /// that is walked, the least tile where several are as near: nothing
    /// stands on it or bars it, no step of it crosses a cliff, and one
    /// walks on from it out of the hub. None where no such walk reaches
    /// the wall.
    pub gate: Option<Tile>,
    /// The tiles a thing may be built on: those inside the claim's own
    /// outline that are clear of every cliff its ground stops at.
    pub buildable: BTreeSet<Tile>,
}

const NEAR: [Tile; 6] = [(1, 0), (0, 1), (-1, 1), (-1, 0), (0, -1), (1, -1)];

/// A footprint's tiles about its first, by how many it has.
fn shape(size: usize) -> &'static [Tile] {
    match size {
        1 => &[(0, 0)],
        3 => &[(0, 0), (1, 0), (0, 1)],
        4 => &[(0, 0), (1, 0), (0, 1), (1, 1)],
        6 => &[(0, 0), (1, 0), (2, 0), (0, 1), (1, 1), (0, 2)],
        _ => &[(0, 0), (1, 0), (0, 1), (-1, 1), (-1, 0), (0, -1), (1, -1)],
    }
}

/// Every way a footprint of `size` tiles can lie with one of them on
/// `(0, 0)`: its tiles, sorted, the tile its first lies on, and how many
/// sixths of a turn it is turned.
fn ways(size: usize) -> Vec<(Vec<Tile>, Tile, u8)> {
    let mut out: BTreeSet<(Vec<Tile>, Tile, u8)> = BTreeSet::new();
    for turn in 0..6u8 {
        let turned: Vec<Tile> = shape(size).iter().map(|&tile| building::turned(tile, turn)).collect();
        for &(aq, ar) in &turned {
            let mut tiles: Vec<Tile> = turned.iter().map(|&(q, r)| (q - aq, r - ar)).collect();
            tiles.sort();
            out.insert((tiles, (-aq, -ar), turn));
        }
    }
    out.into_iter().collect()
}

/// Every way a thing of `kind` can lie with a tile on one of `at`, none
/// twice: one that lies on the same tiles turned another way, or held by
/// another of them, may be entered from another tile.
fn lying(kind: Kind, at: &[Tile]) -> Vec<Seat> {
    let ways = ways(kind.size());
    let mut out: BTreeSet<Seat> = BTreeSet::new();
    for &(q, r) in at {
        for (tiles, first, turn) in &ways {
            let first = (q + first.0, r + first.1);
            let door = building::turned(kind.door(first), *turn);
            out.insert(Seat { tiles: tiles.iter().map(|&(a, b)| (q + a, r + b)).collect(), door: (first.0 + door.0, first.1 + door.1) });
        }
    }
    out.into_iter().collect()
}

/// The tiles a thing of `kind` lying on `tiles` may be entered from: one
/// for each way it lies on them.
pub fn doors(kind: Kind, tiles: &[Tile]) -> Vec<Tile> {
    let mut own = tiles.to_vec();
    own.sort();
    let mut doors: Vec<Tile> = lying(kind, &tiles[..tiles.len().min(1)]).into_iter().filter(|seat| seat.tiles == own).map(|seat| seat.door).collect();
    doors.dedup();
    doors
}

/// The tiles beside a footprint.
fn round(tiles: &[Tile]) -> BTreeSet<Tile> {
    tiles.iter().flat_map(|&(q, r)| NEAR.iter().map(move |&(a, b)| (q + a, r + b))).filter(|tile| !tiles.contains(tile)).collect()
}

/// A length in whole millionths, so two as long but for rounding are as
/// long.
fn millionths(length: f64) -> i64 {
    (length * 1e6).round() as i64
}

fn middle(tiles: &[Tile]) -> Point {
    let sum = tiles.iter().map(|&tile| flat(tile)).fold((0.0, 0.0), |sum, p| (sum.0 + p.0, sum.1 + p.1));
    (sum.0 / tiles.len() as f64, sum.1 / tiles.len() as f64)
}

/// How far apart the nearest tiles of two footprints lie.
fn gap(a: &[Tile], b: &[Tile]) -> f64 {
    a.iter().flat_map(|&s| b.iter().map(move |&t| apart(flat(s), flat(t)))).fold(f64::INFINITY, f64::min)
}

/// The tile a point of the flat lies on.
fn tile_at((x, y): Point) -> Tile {
    let fr = y * 2.0 / 3f64.sqrt();
    let fq = x - fr / 2.0;
    let fs = -fq - fr;
    let (mut q, mut r, s) = (fq.round(), fr.round(), fs.round());
    let (dq, dr, ds) = ((q - fq).abs(), (r - fr).abs(), (s - fs).abs());
    if dq > dr && dq > ds {
        q = -r - s;
    } else if dr > ds {
        r = -q - s;
    }
    (q as i32, r as i32)
}

/// The steps from a tile to every tile no further from it than [`PAST`].
fn within() -> &'static [Tile] {
    static WITHIN: OnceLock<Vec<Tile>> = OnceLock::new();
    WITHIN.get_or_init(|| {
        let reach = PAST.ceil() as i32 + 1;
        (-reach..=reach).flat_map(|q| (-reach..=reach).map(move |r| (q, r))).filter(|&step| apart(flat(step), (0.0, 0.0)) <= PAST + EPS).collect()
    })
}

/// The steps from a tile to every tile nearer it than [`SPACE`].
fn close() -> &'static [Tile] {
    static CLOSE: OnceLock<Vec<Tile>> = OnceLock::new();
    CLOSE.get_or_init(|| {
        let reach = SPACE.ceil() as i32;
        (-reach..=reach).flat_map(|q| (-reach..=reach).map(move |r| (q, r))).filter(|&step| apart(flat(step), (0.0, 0.0)) < SPACE - EPS).collect()
    })
}

/// What a tile is to the ground of a hub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    /// Outside its outline.
    Off,
    /// Inside that, and cut off from the ground by a cliff.
    Cut,
    /// Walked to.
    Walked,
    /// Not walked to, and gone all the way round.
    Round,
}

/// What each tile of a box round an outline is, looked up by its place there.
struct Field {
    low: Tile,
    wide: i32,
    tiles: Vec<At>,
}

impl Field {
    /// `inside` in `q` then `r` order, every tile of it `at`.
    fn of(inside: &[Tile], at: At) -> Field {
        let low = (inside.first().map_or(0, |tile| tile.0), inside.iter().map(|tile| tile.1).min().unwrap_or(0));
        let high = (inside.last().map_or(0, |tile| tile.0), inside.iter().map(|tile| tile.1).max().unwrap_or(0));
        let wide = high.1 - low.1 + 1;
        let mut field = Field { low, wide, tiles: vec![At::Off; ((high.0 - low.0 + 1) * wide) as usize] };
        for &tile in inside {
            field.set(tile, at);
        }
        field
    }

    fn place(&self, (q, r): Tile) -> Option<usize> {
        let (a, b) = (q - self.low.0, r - self.low.1);
        (a >= 0 && b >= 0 && b < self.wide).then(|| (a * self.wide + b) as usize).filter(|&at| at < self.tiles.len())
    }

    fn at(&self, tile: Tile) -> At {
        self.place(tile).map_or(At::Off, |at| self.tiles[at])
    }

    /// Whether `tile` is none of the ground.
    fn off(&self, tile: Tile) -> bool {
        matches!(self.at(tile), At::Off | At::Cut)
    }

    fn set(&mut self, tile: Tile, to: At) {
        if let Some(at) = self.place(tile) {
            self.tiles[at] = to;
        }
    }
}

/// The ground inside an outline: what is walked to from a hub's hearth and
/// not over its stakes, and what that goes all the way round. So whoever is
/// in the hub walks to every tile of its wall, and a cliff with its ground on
/// both sides, or all about it, is inside the hub and no edge of it.
struct Laid {
    /// In `q` then `r` order, as `rim` and `wall` are: [`Lie`] has them.
    ground: Vec<Tile>,
    rim: Vec<Tile>,
    wall: Vec<Tile>,
    field: Field,
}

impl Laid {
    /// Whether one walks to `tile` from the hearth.
    fn walked(&self, tile: Tile) -> bool {
        self.field.at(tile) == At::Walked
    }

    /// Whether a thing may stand on `tile`: one walks to it, and no cliff
    /// the ground stops at is nearer it than a wall is to what it is drawn
    /// round.
    fn clear(&self, (q, r): Tile) -> bool {
        self.walked((q, r)) && within().iter().all(|&(a, b)| self.field.at((q + a, r + b)) != At::Cut)
    }
}

/// Of `zones`, each with its centre, in the order of [`Zone::ALL`], the
/// one whose centre is nearest `tile`: the earlier where two are as near.
pub fn nearest(zones: impl IntoIterator<Item = (Zone, Tile)>, tile: Tile) -> Option<Zone> {
    let here = flat(tile);
    let mut best: Option<(Zone, f64)> = None;
    for (zone, centre) in zones {
        let far = apart(here, flat(centre));
        if best.is_none_or(|(_, near)| far < near - EPS) {
            best = Some((zone, far));
        }
    }
    best.map(|(zone, _)| zone)
}

impl Hub {
    /// The tiles it claims: every tile built on, and every one left open.
    pub fn claim(&self) -> BTreeSet<Tile> {
        let mut all = self.open.clone();
        all.extend(self.items.iter().flat_map(|item| item.tiles.iter().copied()));
        all
    }

    pub fn item(&self, id: u32) -> Option<&Item> {
        self.items.iter().find(|item| item.id == id)
    }

    /// The thing standing on `tile`.
    pub fn on(&self, tile: Tile) -> Option<&Item> {
        self.items.iter().find(|item| item.tiles.contains(&tile))
    }

    pub fn hearth(&self) -> Option<Tile> {
        self.items.iter().find(|item| item.kind.what == What::Hearth).map(|item| item.tiles[0])
    }

    pub fn players(&self) -> u32 {
        self.items.iter().map(|item| item.players).sum()
    }

    pub fn settlers(&self) -> u32 {
        self.items.iter().map(|item| item.settlers).sum()
    }

    /// Its players and its settlers.
    pub fn residents(&self) -> u32 {
        self.players() + self.settlers()
    }

    /// How many its homes house.
    pub fn room(&self) -> u32 {
        self.items.iter().map(|item| item.kind.houses()).sum()
    }

    /// How many settlers it takes: none before a hitching post stands,
    /// then one for the post and one for each player living in it.
    pub fn takes(&self) -> u32 {
        if self.items.iter().any(|item| item.kind.what == What::Post) { 1 + self.players() } else { 0 }
    }

    fn push(&mut self, kind: Kind, tiles: Vec<Tile>, front: Option<Tile>) -> u32 {
        let id = self.next;
        self.next += 1;
        for tile in &tiles {
            self.open.remove(tile);
        }
        self.items.push(Item { id, kind, tiles, players: 0, settlers: 0, front });
        id
    }

    /// Takes thing `id` out of it, its tiles left open ground.
    fn pull(&mut self, id: u32) -> Option<Item> {
        let at = self.items.iter().position(|item| item.id == id)?;
        let item = self.items.remove(at);
        self.open.extend(item.tiles.iter().copied());
        Some(item)
    }

    /// Whether a walker steps between two tiles side by side: no cliff
    /// lies between them.
    fn stepped(&self, a: Tile, b: Tile) -> bool {
        !self.cliffs.contains_key(&(a.min(b), a.max(b)))
    }

    /// The tile its ground is walked from: its hearth, or a home lived in
    /// where a hub that parted has yet to lay one.
    fn root(&self) -> Option<Tile> {
        self.hearth().or_else(|| self.items.iter().find(|item| item.lived() > 0).map(|item| item.tiles[0]))
    }

    /// The ground an outline `past` tiles round `claim` holds, walked from
    /// `root`; all of it where that is none.
    fn laid(&self, root: Option<Tile>, claim: &[Tile], past: f64) -> Laid {
        let inside = enclosed(claim, past);
        let mut field = Field::of(&inside, At::Walked);
        let beside = |(q, r): Tile| NEAR.map(|(a, b)| (q + a, r + b));
        // The cliff each way from each tile, by its place in the field
        let mut sides: Vec<[Option<Cliff>; 6]> = vec![[None; 6]; if self.cliffs.is_empty() { 0 } else { field.tiles.len() }];
        for (&(a, b), &cliff) in self.cliffs.range(((field.low.0 - 1, i32::MIN), (i32::MIN, i32::MIN))..) {
            let way = NEAR.iter().position(|&(q, r)| (a.0 + q, a.1 + r) == b).expect("a cliff lies between two tiles side by side");
            for (tile, way) in [(a, way), (b, (way + 3) % 6)] {
                if let Some(at) = field.place(tile) {
                    sides[at][way] = Some(cliff);
                }
            }
        }
        let about = |field: &Field, tile: Tile| std::iter::zip(beside(tile), field.place(tile).and_then(|at| sides.get(at)).copied().unwrap_or_default());
        // Whether stakes stand on a tile of the ground: something wild comes onto it from off the ground
        let staked = |field: &Field, tile: Tile| about(field, tile).any(|(near, cliff)| cliff != Some(Cliff::Sheer) && field.off(near));
        // Ground cut off is wall to what is left, whose stakes may cut off more
        let mut many = inside.len();
        while let Some(root) = root.filter(|_| !self.cliffs.is_empty()) {
            let mut next = Field::of(&inside, At::Round);
            next.set(root, At::Walked);
            let (mut open, mut walked) = (vec![root], 1);
            while let Some(tile) = open.pop() {
                for (near, cliff) in about(&field, tile) {
                    if cliff.is_some() || next.at(near) != At::Round || field.at(near) != At::Walked {
                        continue;
                    }
                    next.set(near, At::Walked);
                    walked += 1;
                    // Nothing walks on over the stakes that stand on a tile
                    if !staked(&field, near) {
                        open.push(near);
                    }
                }
            }
            // What the edge of the outline is come to from without walking over the ground is cut off, and the rest gone round
            open.extend(inside.iter().copied().filter(|&tile| beside(tile).into_iter().any(|near| next.at(near) == At::Off)));
            while let Some(tile) = open.pop() {
                if next.at(tile) == At::Round {
                    next.set(tile, At::Cut);
                    open.extend(beside(tile));
                }
            }
            field = next;
            if walked == many {
                break;
            }
            many = walked;
        }
        let ground: Vec<Tile> = inside.into_iter().filter(|&tile| !field.off(tile)).collect();
        let rim: Vec<Tile> = ground.iter().copied().filter(|&tile| beside(tile).into_iter().any(|near| field.off(near))).collect();
        let wall = rim.iter().copied().filter(|&tile| staked(&field, tile)).collect();
        Laid { ground, rim, wall, field }
    }

    /// Its own ground.
    fn lays(&self) -> Laid {
        self.laid(self.root(), &self.claim().into_iter().collect::<Vec<_>>(), PAST)
    }

    /// Those of `more` that things may stand on once it claims them: the
    /// most of them that, all claimed together, are each clear
    /// ([`Laid::clear`]). Ground past a cliff is among them once the way
    /// round is inside the outline they make.
    fn joined(&self, mut more: Vec<Tile>) -> Vec<Tile> {
        let claim: Vec<Tile> = self.claim().into_iter().collect();
        while !self.cliffs.is_empty() {
            let laid = self.laid(self.root(), &[&claim[..], &more].concat(), PAST);
            let many = more.len();
            more.retain(|&tile| laid.clear(tile));
            if more.len() == many {
                break;
            }
        }
        more
    }

    /// What it claims once it claims `more`: what of that is joined
    /// ([`Hub::joined`]), and where its wall would then stand a few tiles
    /// short of a cliff, the ground as near that as a thing may stand, so the
    /// cliff is its wall and no stakes stand before it.
    fn claims(&self, more: Vec<Tile>) -> Vec<Tile> {
        let mut all = self.joined(more);
        if self.cliffs.is_empty() {
            return all;
        }
        let held: Vec<Tile> = self.claim().into_iter().chain(all.iter().copied()).collect();
        let laid = self.laid(self.root(), &held, 2.0 * PAST);
        let brink = |&(q, r): &Tile| laid.clear((q, r)) && NEAR.iter().any(|&(a, b)| within().iter().any(|&(c, d)| laid.field.at((q + a + c, r + b + d)) == At::Cut));
        all.extend(enclosed(&held, PAST).into_iter().filter(brink).filter(|tile| !held.contains(tile)));
        self.joined(all)
    }

    /// Whether one walks to every thing in it from its hearth.
    pub fn whole(&self) -> bool {
        let laid = self.lays();
        self.items.iter().all(|item| item.tiles.iter().all(|&tile| laid.walked(tile)))
    }

    /// The tiles within six of `land` that a thing moved off the claim may
    /// go to: those it would be clear on, were the wall drawn as far out.
    fn past(&self, land: &BTreeSet<Tile>) -> BTreeSet<Tile> {
        const OUT: i32 = 6;
        let mut wide: BTreeSet<Tile> = land.iter().flat_map(|&(q, r)| (-OUT..=OUT).flat_map(move |a| (-OUT..=OUT).map(move |b| (q + a, r + b)))).collect();
        if !self.cliffs.is_empty() {
            let laid = self.laid(self.root(), &self.claim().into_iter().collect::<Vec<_>>(), PAST + OUT as f64);
            wide.retain(|&tile| laid.clear(tile));
        }
        wide
    }

    /// Whether the ground takes a thing on `tiles`: none of them barred,
    /// and no two of them either side of a cliff.
    fn grounded(&self, tiles: &[Tile]) -> bool {
        tiles.iter().all(|tile| !self.barred.contains(tile)) && tiles.iter().all(|&a| tiles.iter().all(|&b| self.stepped(a, b)))
    }

    /// Whether a thing may stand on `tiles`: the ground takes it there
    /// ([`Hub::grounded`]), and it is [`SPACE`] from every other thing
    /// but those `but` names.
    fn fits(&self, tiles: &[Tile], but: &[u32]) -> bool {
        self.fits_among(&self.stood(), tiles, but)
    }

    /// The number of the thing standing on each tile built on.
    fn stood(&self) -> HashMap<Tile, u32> {
        self.items.iter().flat_map(|item| item.tiles.iter().map(|&tile| (tile, item.id))).collect()
    }

    /// [`Hub::fits`], for a hub asked of many places: `stood` is what
    /// stands on each of its tiles ([`Hub::stood`]).
    fn fits_among(&self, stood: &HashMap<Tile, u32>, tiles: &[Tile], but: &[u32]) -> bool {
        self.grounded(tiles) && tiles.iter().all(|&(q, r)| close().iter().all(|&(a, b)| stood.get(&(q + a, r + b)).is_none_or(|id| but.contains(id))))
    }

    /// The zone `tile` is drawn as: that whose centre is nearest it, the
    /// earlier of [`Zone::ALL`] where two are as near.
    pub fn zone_at(&self, tile: Tile) -> Option<Zone> {
        nearest(self.zones.iter().map(|(&zone, &centre)| (zone, centre)), tile)
    }

    /// Whether `tile` lies in `zone`: no centre is nearer it than the
    /// zone's, so zones centred on one tile share all their ground.
    pub fn in_zone(&self, zone: Zone, tile: Tile) -> bool {
        let Some(&centre) = self.zones.get(&zone) else { return false };
        let (here, far) = (flat(tile), apart(flat(tile), flat(centre)));
        self.zones.values().all(|&other| apart(here, flat(other)) >= far - EPS)
    }

    /// Whether a building has no zone under it: its zone is gone, or it
    /// stands with no tile in it. Such a one is never upgraded.
    pub fn stranded(&self, item: &Item) -> bool {
        item.kind.building() && !item.tiles.iter().any(|&tile| self.in_zone(item.kind.what.zone(), tile))
    }

    /// Whether a building is stranded with no one living in it: it comes
    /// down by hand, or to make room for a thing no open ground takes.
    /// Never one the hub is run from, its settlers' post among them.
    fn derelict(&self, item: &Item) -> bool {
        item.kind.what.zone() != Zone::Logistics && self.stranded(item) && item.lived() == 0
    }

    /// Those of `tiles` in the zone of `kind`.
    fn cell(&self, kind: Kind, tiles: &BTreeSet<Tile>) -> BTreeSet<Tile> {
        tiles.iter().copied().filter(|&tile| self.in_zone(kind.what.zone(), tile)).collect()
    }

    /// How its claim lies on the ground.
    pub fn lies(&self) -> Lie {
        let (laid, gate) = self.walk();
        Lie { ground: laid.ground, rim: laid.rim, wall: laid.wall, gate, buildable: self.buildable() }
    }

    /// The tiles a thing may be built on, as [`Lie`] has them.
    fn buildable(&self) -> BTreeSet<Tile> {
        let laid = self.lays();
        enclosed(&self.claim().into_iter().collect::<Vec<_>>(), 0.0).into_iter().filter(|&tile| laid.clear(tile)).collect()
    }

    /// How long its wall is: as long as its outline, whether stakes stand
    /// along it or a cliff does.
    pub fn wall(&self) -> usize {
        edge(&self.claim().into_iter().collect::<Vec<_>>(), PAST)
    }

    /// Its ground, and the way in through its wall, as [`Lie`] has them.
    fn walk(&self) -> (Laid, Option<Tile>) {
        let laid = self.lays();
        let gate = self.gated(&laid, |_| 0);
        (laid, gate)
    }

    /// The tile of its wall that is its way in ([`Lie::gate`]): of those as
    /// near the hearth, the one `by` says least of.
    pub fn way_in<K: Ord>(&self, by: impl Fn(Tile) -> K) -> Option<Tile> {
        self.gated(&self.lays(), by)
    }

    fn gated<K: Ord>(&self, laid: &Laid, by: impl Fn(Tile) -> K) -> Option<Tile> {
        let hearth = self.hearth()?;
        let shut: HashSet<Tile> = self.items.iter().flat_map(|item| item.tiles.iter().copied()).chain(self.barred.iter().copied()).collect();
        let wall: HashSet<Tile> = laid.wall.iter().copied().collect();
        let beside = |(q, r): Tile| NEAR.map(|(a, b)| (q + a, r + b));
        let leaves = |tile: Tile| beside(tile).into_iter().any(|out| laid.field.off(out) && self.stepped(tile, out));
        let mut steps = HashMap::from([(hearth, 0u32)]);
        let mut open = VecDeque::from([hearth]);
        while let Some(tile) = open.pop_front() {
            for near in beside(tile) {
                if steps.contains_key(&near) || !laid.walked(near) || shut.contains(&near) || !self.stepped(tile, near) {
                    continue;
                }
                steps.insert(near, steps[&tile] + 1);
                // The rest of the wall is stakes, and no way goes on over them
                if !wall.contains(&near) {
                    open.push_back(near);
                }
            }
        }
        laid.wall.iter().copied().filter(|&tile| leaves(tile)).filter_map(|tile| Some((*steps.get(&tile)?, by(tile), tile))).min().map(|(.., tile)| tile)
    }

    /// Its cliffs with a tile of either side inside its outline: all that say
    /// where its ground stops.
    pub fn bounds(&self) -> BTreeMap<(Tile, Tile), Cliff> {
        let inside = enclosed(&self.claim().into_iter().collect::<Vec<_>>(), PAST);
        self.cliffs.iter().filter(|((a, b), _)| [a, b].into_iter().any(|tile| inside.binary_search(tile).is_ok())).map(|(&pair, &cliff)| (pair, cliff)).collect()
    }

    /// Settles it once it has changed: its logistics zone on its hearth
    /// where it has none yet, and its settlers as many as it takes and has
    /// room for. One who
    /// comes takes the first room free, and the last to come is the first
    /// to go.
    pub fn peopled(mut self) -> Hub {
        if let Some(hearth) = self.hearth() {
            self.zones.entry(Zone::Logistics).or_insert(hearth);
        }
        let need = self.takes();
        let mut have = self.settlers();
        for item in self.items.iter_mut().filter(|item| item.kind.houses() > 0) {
            while have < need && item.lived() < item.kind.houses() {
                item.settlers += 1;
                have += 1;
            }
        }
        for item in self.items.iter_mut().rev() {
            while have > need && item.settlers > 0 {
                item.settlers -= 1;
                have -= 1;
            }
        }
        self
    }

    /// The place to raise a one-tile thing of `kind` next, in its zone and
    /// clear of every cliff its ground stops at: beside the most homes lived
    /// in, then where it lengthens the wall least, then nearest its zone's
    /// centre.
    fn beside(&self, kind: Kind) -> Option<Tile> {
        let zone = kind.what.zone();
        let centre = flat(*self.zones.get(&zone)?);
        let all = self.claim();
        let tiles: Vec<Tile> = all.iter().copied().collect();
        let (hull, stood) = (corners(&tiles), self.stood());
        let mut seen: HashSet<Tile> = HashSet::new();
        let mut places: Vec<(usize, f64, f64, Tile)> = Vec::new();
        for &(cq, cr) in &tiles {
            for a in -4..=4 {
                for b in -4..=4 {
                    let tile = (cq + a, cr + b);
                    if !seen.insert(tile) || !self.fits_among(&stood, &[tile], &[]) || !self.in_zone(zone, tile) {
                        continue;
                    }
                    let lived = self.items.iter().filter(|item| item.kind.houses() > 0 && item.lived() > 0 && gap(&[tile], &item.tiles) < SPACE + EPS).count();
                    let longer = if all.contains(&tile) { 0.0 } else { longer(&hull, &[flat(tile)]) };
                    places.push((lived, longer, apart(flat(tile), centre), tile));
                }
            }
        }
        places.sort_by_key(|&(lived, longer, far, tile)| (Reverse(lived), millionths(longer), millionths(far), tile));
        places.into_iter().map(|(.., tile)| tile).find(|&tile| !self.joined(vec![tile]).is_empty())
    }

    /// Whether a footprint lying as `seat` has a path beside it anywhere
    /// but at its entry.
    fn on_path(&self, seat: &Seat) -> bool {
        round(&seat.tiles).iter().any(|tile| *tile != seat.door && self.paths.contains_key(tile))
    }

    /// Whether a footprint lying as `seat` stands a tile back from a
    /// path: none beside it, and its entry opening on a path or on a tile
    /// beside one.
    fn set_back(&self, seat: &Seat) -> bool {
        let (q, r) = seat.door;
        !self.on_path(seat) && (self.paths.contains_key(&seat.door) || NEAR.iter().any(|&(a, b)| self.paths.contains_key(&(q + a, r + b))))
    }

    /// Whether the entry of a footprint lying as `seat` opens on ground
    /// that is walked: a tile nothing bars, with no cliff between it and
    /// the footprint.
    fn opens(&self, seat: &Seat) -> bool {
        let (q, r) = seat.door;
        let stepped = |tile: &Tile| NEAR.iter().any(|&(a, b)| (q + a, r + b) == *tile) && self.stepped(seat.door, *tile);
        !self.barred.contains(&seat.door) && seat.tiles.iter().any(stepped)
    }

    /// Whether the change from `was` to it cuts a way off: the walk from
    /// the hearth to the wall, or the path to a building's front, where
    /// `was` had the way or did not have the building; or stands a building
    /// too near a cliff its ground stops at ([`Laid::clear`]), where `was`
    /// did not.
    fn cuts(&self, was: &Hub) -> bool {
        let shut = |hub: &Hub| hub.walk().1.is_none();
        let off = |hub: &Hub| {
            let mut off: HashSet<Tile> = hub.items.iter().filter_map(|item| item.front).filter(|front| !hub.paths.contains_key(front)).collect();
            if !hub.cliffs.is_empty() {
                let laid = hub.lays();
                off.extend(hub.items.iter().flat_map(|item| item.tiles.iter().copied()).filter(|&tile| !laid.clear(tile)));
            }
            off
        };
        !off(self).is_subset(&off(was)) || shut(self) && !shut(was)
    }

    /// Every way a thing of `kind` may stand, all of it on `on` and none
    /// of it on a path, [`SPACE`] from everything but those `but` names,
    /// its entry on ground that is walked, with how far it is from `from`:
    /// those that stand a tile back from a path first, then those with no
    /// path beside them, then the rest, the nearest of each first.
    fn seats(&self, kind: Kind, from: Point, on: &BTreeSet<Tile>, but: &[u32]) -> impl Iterator<Item = (Seat, f64)> {
        let at: Vec<Tile> = on.iter().copied().collect();
        let stood = self.stood();
        let stands = |seat: &Seat| seat.tiles.iter().all(|tile| on.contains(tile) && !self.paths.contains_key(tile)) && self.opens(seat) && self.fits_among(&stood, &seat.tiles, but);
        let mut seats: Vec<(u8, i64, f64, Seat)> = lying(kind, &at)
            .into_iter()
            .filter(stands)
            .map(|seat| {
                let far = apart(middle(&seat.tiles), from);
                let back = if self.set_back(&seat) { 0 } else if self.on_path(&seat) { 2 } else { 1 };
                (back, millionths(far), far, seat)
            })
            .collect();
        seats.sort_by_key(|&(back, far, ..)| (back, far));
        seats.into_iter().map(|(.., far, seat)| (seat, far))
    }

    /// The first of [`Hub::seats`].
    fn placed(&self, kind: Kind, from: Point, on: &BTreeSet<Tile>, but: &[u32]) -> Option<(Seat, f64)> {
        self.seats(kind, from, on, but).next()
    }

    /// A place for a thing of `kind` as near `from` as it fits
    /// on `on`: in its own zone; then, where `past` names ground beyond
    /// `on`, in its own zone there; in another zone where its own has no
    /// room; and where no open ground takes it, on ground of its own zone
    /// a derelict building holds, which is taken out of the hub and handed
    /// back. Outside its zone it would stand derelict itself, and the next
    /// would take its ground the same. Of the places as good, the first
    /// that `takes`, given the hub it would stand in. With the place,
    /// whether it lies past `on`.
    fn seated(&mut self, kind: Kind, from: Point, on: &BTreeSet<Tile>, past: Option<&BTreeSet<Tile>>, but: &[u32], takes: &dyn Fn(&Hub, &Seat) -> bool) -> Option<(Seat, bool, Vec<Item>)> {
        let own = self.cell(kind, on);
        let first = |on: &BTreeSet<Tile>| self.seats(kind, from, on, but).map(|(seat, _)| seat).find(|seat| takes(self, seat));
        if let Some(seat) = first(&own) {
            return Some((seat, false, Vec::new()));
        }
        if let Some(seat) = past.and_then(|past| first(&self.cell(kind, past))) {
            return Some((seat, true, Vec::new()));
        }
        if let Some(seat) = first(on) {
            return Some((seat, false, Vec::new()));
        }
        let derelict: Vec<u32> = self.items.iter().filter(|item| self.derelict(item)).map(|item| item.id).collect();
        let skip = [but, &derelict[..]].concat();
        let (seat, hub, wrecked) = self.seats(kind, from, &own, &skip).find_map(|(seat, _)| {
            let mut hub = self.clone();
            let near: Vec<u32> = derelict.iter().copied().filter(|&id| self.item(id).is_some_and(|item| gap(&seat.tiles, &item.tiles) < SPACE - EPS)).collect();
            let wrecked: Vec<Item> = near.into_iter().filter_map(|id| hub.pull(id)).collect();
            takes(&hub, &seat).then_some((seat, hub, wrecked))
        })?;
        *self = hub;
        Some((seat, false, wrecked))
    }

    /// Gives each building with no front the one nearest the hearth of
    /// those it may be entered from as it lies. What holds the hub says first which way a
    /// building that stands is turned; this is for the rest.
    pub fn fronted(mut self) -> Hub {
        let hearth = self.hearth().map(flat);
        for item in self.items.iter_mut().filter(|item| item.kind.building() && item.front.is_none()) {
            let far = |door: &Tile| hearth.map_or(0.0, |hearth| apart(flat(*door), hearth));
            item.front = doors(item.kind, &item.tiles).into_iter().min_by(|a, b| far(a).total_cmp(&far(b)).then(a.cmp(b)));
        }
        self
    }

    /// Its paths, settled once it has changed. They are a tree from the
    /// hearth, each tile of one kept with the next tile toward the
    /// hearth: one path ends at the way in, and one at the front of every
    /// building. What still leads to the hearth is left as it lies. A
    /// front or a way in cut off is joined again by a walk over nothing
    /// standing, nothing barred, no cliff and no tile of the wall: round
    /// ground left open to be built on where it can, then laying the
    /// fewest new tiles, a tile beside a building counted as [`CLEAR`]
    /// more, so it runs a tile clear of the buildings it passes unless
    /// that is far out of its way, and only its first tile, the front, is
    /// beside the building it is for. A stretch that leads to no front
    /// and no way in is gone.
    pub fn pathed(mut self) -> Hub {
        let was = std::mem::take(&mut self.paths);
        let Some(root) = self.hearth() else { return self };
        let laid = self.lays();
        let built: HashSet<Tile> = self.items.iter().flat_map(|item| item.tiles.iter().copied()).collect();
        let wall: HashSet<Tile> = laid.wall.iter().copied().filter(|tile| Some(*tile) != self.gate).collect();
        let walked: HashSet<Tile> = laid.ground.iter().copied().filter(|tile| laid.walked(*tile) && !built.contains(tile) && !wall.contains(tile) && !self.barred.contains(tile)).collect();
        let beside = |(q, r): Tile| NEAR.map(|(a, b)| (q + a, r + b));
        // The tiles beside a building: the hearth is none, and paths meet at it
        let shy: HashSet<Tile> = self.items.iter().filter(|item| item.kind.building()).flat_map(|item| round(&item.tiles)).collect();
        // What of the paths still leads to the hearth
        let mut tree: HashMap<Tile, Tile> = HashMap::new();
        let mut lost: HashSet<Tile> = HashSet::new();
        for &tile in was.keys() {
            let mut chain: Vec<Tile> = Vec::new();
            let mut at = tile;
            let leads = loop {
                if tree.contains_key(&at) {
                    break true;
                }
                let Some(&next) = was.get(&at) else { break false };
                if lost.contains(&at) || chain.contains(&at) || !walked.contains(&at) || !beside(at).contains(&next) || !self.stepped(at, next) {
                    break false;
                }
                chain.push(at);
                if next == root {
                    break true;
                }
                at = next;
            };
            for link in chain {
                if leads {
                    tree.insert(link, was[&link]);
                } else {
                    lost.insert(link);
                }
            }
        }
        let cost = |tile: Tile| (if self.open.contains(&tile) { 1_000_000 } else { 0 }) + (if was.contains_key(&tile) { 0 } else { 1_000 }) + 1u64;
        // The walk from `start` to the tree that costs least, laid into it: whether there is one
        let join = |tree: &mut HashMap<Tile, Tile>, start: Tile| -> bool {
            if !walked.contains(&start) {
                return false;
            }
            let mut by: HashMap<Tile, Option<Tile>> = HashMap::new();
            let mut open = BinaryHeap::from([Reverse((if tree.contains_key(&start) { 0 } else { cost(start) }, start, None::<Tile>))]);
            while let Some(Reverse((spent, tile, from))) = open.pop() {
                if by.contains_key(&tile) {
                    continue;
                }
                by.insert(tile, from);
                // It ends on a tile of the tree, or beside the hearth
                let to = tree.get(&tile).copied().or_else(|| (beside(tile).contains(&root) && self.stepped(tile, root)).then_some(root));
                if let Some(to) = to {
                    let (mut at, mut next) = (Some(tile), to);
                    while let Some(link) = at {
                        tree.entry(link).or_insert(next);
                        (next, at) = (link, by[&link]);
                    }
                    return true;
                }
                for near in beside(tile) {
                    if walked.contains(&near) && !by.contains_key(&near) && self.stepped(tile, near) {
                        let more = if tree.contains_key(&near) { 1 } else { cost(near) + if shy.contains(&near) { CLEAR * 1_000 } else { 0 } };
                        open.push(Reverse((spent + more, near, Some(tile))));
                    }
                }
            }
            false
        };
        let fronts: Vec<Tile> = self.gate.into_iter().chain(self.items.iter().filter_map(|item| item.front)).collect();
        let ends: Vec<Tile> = fronts.into_iter().filter(|&end| join(&mut tree, end)).collect();
        for end in ends {
            let mut at = end;
            while at != root && !self.paths.contains_key(&at) {
                let next = tree[&at];
                self.paths.insert(at, next);
                at = next;
            }
        }
        self
    }

    /// The ground it may build on: inside its claim's outline, and what
    /// it has left open, clear of every cliff its ground stops at.
    fn land(&self) -> BTreeSet<Tile> {
        let laid = self.lays();
        let mut land = self.buildable();
        land.extend(self.open.iter().copied().filter(|&tile| laid.clear(tile)));
        land
    }

    /// The tiles walked from `from` to `to` over its ground, both among
    /// them, by the fewest steps and over no tile of its wall. None where no
    /// such walk joins them.
    fn way(&self, from: Tile, to: Tile) -> Option<Vec<Tile>> {
        let laid = self.lays();
        let mut by: HashMap<Tile, Tile> = HashMap::from([(from, from)]);
        let mut open = VecDeque::from([from]);
        while let Some(at) = open.pop_front() {
            if at == to {
                let mut way = vec![to];
                while way[way.len() - 1] != from {
                    way.push(by[&way[way.len() - 1]]);
                }
                return Some(way);
            }
            for near in NEAR.map(|(a, b)| (at.0 + a, at.1 + b)) {
                if laid.walked(near) && !laid.wall.contains(&near) && self.stepped(at, near) && !by.contains_key(&near) {
                    by.insert(near, at);
                    open.push_back(near);
                }
            }
        }
        None
    }

    /// `homes` and `root`, with the way from `root` over its ground to each
    /// of them a cliff would part from it inside the outline of them all: the
    /// least a hub that keeps them claims.
    fn led(&self, root: Tile, homes: &[Tile]) -> Vec<Tile> {
        let mut all = [homes, &[root]].concat();
        for &home in homes {
            if !self.cliffs.is_empty() && !self.laid(Some(root), &all, PAST).walked(home) {
                all.extend(self.way(root, home).unwrap_or_default());
            }
        }
        all
    }
}

/// A camp: the hearth on `tile`, and ground claimed for four things round
/// it, left open until they are raised, on ground with no cliff.
pub fn camp(tile: Tile) -> Hub {
    camp_on(tile, BTreeMap::new())
}

/// How many things a camp has ground for.
pub const CAMPS: usize = 4;

/// How far from its hearth the ground a camp is laid on is asked after, in
/// tiles: four things, each a few tiles from the last, and the wall past them.
pub const CAMPED: i32 = 20;

/// A camp on ground with `cliffs`. Where they leave no room for all four
/// things it claims ground for as many as there is, fewer than [`CAMPS`].
pub fn camp_on(tile: Tile, cliffs: BTreeMap<(Tile, Tile), Cliff>) -> Hub {
    let mut hub = Hub { wants: CAMP, zones: BTreeMap::from([(Zone::Logistics, tile), (Zone::Residential, tile)]), items: Vec::new(), open: BTreeSet::new(), next: 1, barred: BTreeSet::new(), cliffs, paths: BTreeMap::new(), gate: None };
    hub.push(Kind::HEARTH, vec![tile], None);
    for what in [What::Post, What::Home, What::Home, What::Wagon] {
        if let Some(at) = hub.beside(Kind::first(what)) {
            hub.push(Kind::first(what), vec![at], None);
        }
    }
    let marks: Vec<u32> = hub.items.iter().skip(1).map(|item| item.id).collect();
    for id in marks {
        hub.pull(id);
    }
    hub.next = 2;
    if hub.open.len() == CAMPS {
        let brought = hub.claims(Vec::new());
        hub.open.extend(brought);
    }
    hub.peopled().pathed()
}

/// How long a wall a hub for `residents` is planned to: a camp's, times
/// how many camps' worth they are to [`POWER`]. None for none.
pub fn wall_for(residents: u32) -> usize {
    static CAMP_WALL: OnceLock<usize> = OnceLock::new();
    if residents == 0 {
        return 0;
    }
    let camp_wall = *CAMP_WALL.get_or_init(|| camp((0, 0)).lies().wall.len());
    (camp_wall as f64 * (residents as f64 / CAMP as f64).powf(POWER)).round() as usize
}

/// How long a wall a hub's residents hold between them: that planned for
/// as many, and none where no one lives.
pub fn held(hub: &Hub) -> usize {
    wall_for(hub.residents())
}

/// The longest wall a hub's residents defend: what they hold and
/// [`FORGIVEN`] past it. A hub no one lives in defends none.
pub fn defended(hub: &Hub) -> usize {
    if hub.residents() == 0 { 0 } else { held(hub) + FORGIVEN }
}

/// A player moved into home `id` of `hub`, or out of it where `out`. One
/// moving into a home full of settlers puts one out only where another
/// home has room for that settler, who goes there. None where the home is
/// full of players, or the settler has nowhere to go, or no player lives
/// there to leave.
pub fn lodge(hub: &Hub, id: u32, out: bool) -> Option<Outcome> {
    let mut hub = hub.clone();
    let at = hub.items.iter().position(|item| item.id == id && item.kind.houses() > 0)?;
    if out {
        if hub.items[at].players == 0 {
            return None;
        }
        hub.items[at].players -= 1;
    } else {
        let houses = hub.items[at].kind.houses();
        if hub.items[at].players >= houses {
            return None;
        }
        if hub.items[at].lived() >= houses {
            let other = hub.items.iter().position(|item| item.id != id && item.lived() < item.kind.houses())?;
            hub.items[at].settlers -= 1;
            hub.items[other].settlers += 1;
        }
        hub.items[at].players += 1;
    }
    Some(Outcome { hub: hub.peopled(), built: Vec::new(), moved: Vec::new(), razed: Vec::new() })
}

/// A building of `what` raised in `hub` as near its zone's centre as it
/// fits on the hub's claim: in its zone, in another only where its own
/// has no room, and where no open ground takes it, on ground of its zone
/// a derelict building holds, which comes down for it. None where its zone is not
/// placed, or it fits nowhere it cuts no way off ([`Hub::cuts`]).
pub fn raise(hub: &Hub, what: What) -> Option<Outcome> {
    let kind = Kind::first(what);
    if !kind.building() {
        return None;
    }
    let was = hub;
    let mut hub = hub.clone();
    let centre = flat(*hub.zones.get(&what.zone())?);
    let land = hub.land();
    let (seat, _, wrecked) = hub.seated(kind, centre, &land, None, &[], &|hub, seat| !with(hub, kind, seat).hub.cuts(was))?;
    Some(Outcome { razed: wrecked.iter().map(|item| item.id).collect(), ..with(&hub, kind, &seat) })
}

/// `hub` with a thing of `kind` raised in it, lying as `seat`.
fn with(hub: &Hub, kind: Kind, seat: &Seat) -> Outcome {
    let mut hub = hub.clone();
    let id = hub.push(kind, seat.tiles.clone(), Some(seat.door));
    Outcome { hub: hub.peopled().pathed(), built: vec![id], moved: Vec::new(), razed: Vec::new() }
}

/// A building of `what` raised on `tile` of `hub`, where a player puts it:
/// the tile is on the hub's claim and no path, in the building's zone, and
/// [`SPACE`] from everything standing, and it cuts no way off
/// ([`Hub::cuts`]). It opens as [`Hub::seats`] turns it there. None where
/// it is not.
pub fn raise_at(hub: &Hub, what: What, tile: Tile) -> Option<Outcome> {
    hub.land().contains(&tile).then(|| on(hub, what, tile)).flatten()
}

/// [`raise_at`], on a tile known to be on the hub's claim.
fn on(hub: &Hub, what: What, tile: Tile) -> Option<Outcome> {
    let kind = Kind::first(what);
    if !kind.building() || !hub.in_zone(what.zone(), tile) {
        return None;
    }
    hub.seats(kind, flat(tile), &BTreeSet::from([tile]), &[]).map(|(seat, _)| with(hub, kind, &seat)).find(|raised| !raised.hub.cuts(hub))
}

/// The tile of `hub` nearest `tile` a player may raise a building of
/// `what` on ([`raise_at`]), of those `takes` does.
pub fn site(hub: &Hub, what: What, tile: Tile, takes: impl Fn(Tile) -> bool) -> Option<Tile> {
    let mut near: Vec<Tile> = hub.land().into_iter().filter(|&at| takes(at)).collect();
    near.sort_by_key(|&at| (qrz::hex_distance(at, tile), at));
    near.into_iter().find(|&at| on(hub, what, at).is_some())
}

/// Building `id` of `hub` upgraded: the change that changes least. Its
/// footprint grows over as many of its own tiles as the new shape lies
/// on. A home takes in the lesser homes that then stand too near, and the
/// nearest after them, for as long as it has the room theirs gave, so the
/// hub houses as many as it did on less ground. Whatever else stands too
/// near moves to the nearest place it fits, and a derelict building comes
/// down. A thing moved stays in its own zone while that has room for it
/// inside the wall, past the hub's claim where it must, and the wall goes
/// out round it; nothing else leaves the claim unless there is no room on
/// it at all. Of the ways it may lie that change as little, it is turned
/// to open where the least path is laid. None where it is upgraded no
/// further, is stranded, or lies no way that cuts no way off
/// ([`Hub::cuts`]).
pub fn upgrade(hub0: &Hub, id: u32) -> Option<Outcome> {
    let from = hub0.item(id)?.clone();
    let to = from.kind.next()?;
    if hub0.stranded(&from) {
        return None;
    }
    let land = hub0.buildable();
    // The ground inside the wall, claimed or not
    let laid = hub0.lays();
    let wall: HashSet<Tile> = laid.wall.iter().copied().collect();
    let inner: BTreeSet<Tile> = laid.ground.iter().copied().filter(|tile| !wall.contains(tile) && laid.clear(*tile)).collect();
    let kept = |tiles: &[Tile]| from.tiles.iter().filter(|tile| tiles.contains(tile)).count();
    // Every way the larger footprint lies over the thing's own tiles, that the ground takes
    let each: Vec<Seat> = lying(to, &from.tiles).into_iter().filter(|seat| hub0.grounded(&seat.tiles) && hub0.opens(seat)).collect();
    let most = each.iter().map(|seat| kept(&seat.tiles)).max()?;
    let mut best: Option<(Vec<f64>, Outcome)> = None;
    for seat in each.into_iter().filter(|seat| kept(&seat.tiles) == most) {
        let tiles = seat.tiles.clone();
        let mut hub = hub0.clone();
        let mut razed: Vec<Item> = Vec::new();
        let mut moved: Vec<Moved> = Vec::new();
        let mut wrecked = 0;
        let mut mine = hub.pull(id)?;
        mine.kind = to;
        mine.tiles = tiles.clone();
        mine.front = Some(seat.door);
        let mut spare = to.houses() as i64 - from.kind.houses() as i64;
        let lesser = |item: &Item, spare: i64| item.kind.houses() > 0 && item.kind.houses() < to.houses() && item.kind.houses() as i64 <= spare;
        // What then stands too near: a lesser home is taken in, a derelict building comes down, the rest move
        let mut near: Vec<(u32, u32)> = hub.items.iter().filter(|item| gap(&tiles, &item.tiles) < SPACE - EPS).map(|item| (item.lived(), item.id)).collect();
        near.sort();
        let mut shift: Vec<u32> = Vec::new();
        for (_, other) in near {
            let item = hub.item(other)?;
            if lesser(item, spare) {
                let item = hub.pull(other)?;
                mine.players += item.players;
                mine.settlers += item.settlers;
                spare -= item.kind.houses() as i64;
                razed.push(item);
            } else if hub.derelict(item) {
                razed.extend(hub.pull(other));
                wrecked += 1;
            } else {
                shift.push(other);
            }
        }
        // The hearth is the hub's heart: a change that would move it is the last taken
        let heart = shift.iter().any(|&other| hub.item(other).is_some_and(|item| item.kind.what == What::Hearth));
        let mut out = tiles.iter().any(|tile| !land.contains(tile));
        for tile in &tiles {
            hub.open.remove(tile);
        }
        hub.items.push(mine);
        shift.sort_by_key(|&other| (std::cmp::Reverse(hub.item(other).map_or(0, |item| item.tiles.len())), other));
        let mut seats = true;
        for other in shift {
            let item = hub.item(other)?.clone();
            let was = middle(&item.tiles);
            let mut spot = None;
            loop {
                let mut all = land.clone();
                all.extend(hub.open.iter().copied().filter(|&tile| laid.clear(tile)));
                if let Some((to, past, down)) = hub.seated(item.kind, was, &all, Some(&inner), &[other], &|_, _| true) {
                    wrecked += down.len();
                    razed.extend(down);
                    out |= past;
                    spot = Some(to);
                    break;
                }
                // No room: the nearest lesser home is taken in to make it
                let give = hub.items.iter().filter(|o| o.id != id && o.id != other && lesser(o, spare)).min_by(|a, b| apart(middle(&a.tiles), was).total_cmp(&apart(middle(&b.tiles), was)).then(a.id.cmp(&b.id))).map(|o| o.id);
                let Some(give) = give else { break };
                let taken = hub.pull(give)?;
                let mine = hub.items.iter_mut().find(|item| item.id == id)?;
                mine.players += taken.players;
                mine.settlers += taken.settlers;
                spare -= taken.kind.houses() as i64;
                razed.push(taken);
            }
            if spot.is_none() {
                // No room on the claim: the nearest place past it, and the wall goes out
                let wide = hub0.past(&land);
                spot = hub.placed(item.kind, was, &hub.cell(item.kind, &wide), &[other]).or_else(|| hub.placed(item.kind, was, &wide, &[other])).map(|(to, _)| to);
                out = true;
            }
            let Some(to) = spot else {
                seats = false;
                break;
            };
            hub.open.extend(item.tiles.iter().copied());
            for tile in &to.tiles {
                hub.open.remove(tile);
            }
            moved.push(Moved { id: other, kind: item.kind, from: item.tiles.clone(), to: to.tiles.clone() });
            let shifted = hub.items.iter_mut().find(|item| item.id == other)?;
            (shifted.tiles, shifted.front) = (to.tiles, Some(to.door));
        }
        if !seats {
            continue;
        }
        // Then it fills: the nearest lesser homes come in for as long as it has the room theirs gave
        let mid = middle(&tiles);
        while let Some(give) = hub.items.iter().filter(|o| o.id != id && lesser(o, spare)).min_by(|a, b| apart(middle(&a.tiles), mid).total_cmp(&apart(middle(&b.tiles), mid)).then(a.id.cmp(&b.id))).map(|o| o.id) {
            let taken = hub.pull(give)?;
            let mine = hub.items.iter_mut().find(|item| item.id == id)?;
            mine.players += taken.players;
            mine.settlers += taken.settlers;
            spare -= taken.kind.houses() as i64;
            razed.push(taken);
        }
        let hub = hub.peopled().pathed();
        if hub.cuts(hub0) {
            continue;
        }
        // How much path it lays: a footprint turned to open on a path the hub has lays the least
        let laid = hub.paths.keys().filter(|tile| !hub0.paths.contains_key(tile)).count();
        let astray = tiles.iter().filter(|&&tile| !hub.in_zone(to.what.zone(), tile)).count();
        let changed: usize = moved.iter().map(|m| m.from.len()).sum::<usize>() + razed.iter().map(|item| item.tiles.len()).sum::<usize>();
        let walked: f64 = moved.iter().map(|m| apart(middle(&m.from), middle(&m.to))).sum();
        let score = vec![heart as u8 as f64, out as u8 as f64, wrecked as f64, astray as f64, (moved.len() + razed.len()) as f64, changed as f64, laid as f64, walked];
        let less = |a: &[f64], b: &[f64]| a.iter().zip(b).find(|(a, b)| (**a - **b).abs() > 1e-9).is_some_and(|(a, b)| a < b);
        if best.as_ref().is_none_or(|(least, _)| less(&score, least)) {
            best = Some((score, Outcome { hub, built: vec![id], moved, razed: razed.iter().map(|item| item.id).collect() }));
        }
    }
    best.map(|(_, outcome)| outcome)
}

/// Building `id` of `hub` a level down: on as many of its own tiles as
/// the smaller shape lies on, the rest left open ground, and taken down
/// from the first level. Its settlers find room elsewhere. None for the
/// hearth, a home with more players living in it than it would house, or
/// where it cuts a way off ([`Hub::cuts`]).
pub fn downgrade(hub: &Hub, id: u32) -> Option<Outcome> {
    let was = hub;
    let from = hub.item(id)?.clone();
    if !from.kind.building() {
        return None;
    }
    let to = from.kind.before();
    let houses = to.map_or(0, Kind::houses);
    if from.players > houses {
        return None;
    }
    let mut hub = hub.clone();
    let mut mine = hub.pull(id)?;
    if let Some(to) = to {
        let kept = |tiles: &[Tile]| from.tiles.iter().filter(|tile| tiles.contains(tile)).count();
        // On as many of its own tiles as it can, opening where it did, or on a path
        let opens = |seat: &Seat| if Some(seat.door) == from.front { 0 } else if hub.paths.contains_key(&seat.door) { 1 } else { 2 };
        let seat = lying(to, &from.tiles)
            .into_iter()
            .filter(|seat| hub.opens(seat) && hub.fits(&seat.tiles, &[]))
            .max_by(|a, b| kept(&a.tiles).cmp(&kept(&b.tiles)).then(opens(b).cmp(&opens(a))).then(b.cmp(a)))?;
        for tile in &seat.tiles {
            hub.open.remove(tile);
        }
        mine.kind = to;
        mine.tiles = seat.tiles;
        mine.front = Some(seat.door);
        mine.settlers = mine.settlers.min(houses - mine.players);
        hub.items.push(mine);
    }
    let hub = lapsed(hub).peopled().pathed();
    if hub.cuts(was) {
        return None;
    }
    Some(Outcome { hub, built: to.map(|_| id).into_iter().collect(), moved: Vec::new(), razed: to.is_none().then_some(id).into_iter().collect() })
}

/// `zone` of `hub` centred on `tile`, placed or moved: nothing standing
/// changes, and what is built from then on follows it. None before the
/// hub is planned for as many as the zone takes, or anywhere but inside
/// its wall. The logistics zone starts on the hearth, as the residential
/// does, and is moved as any other.
pub fn zone(hub: &Hub, zone: Zone, tile: Tile) -> Option<Outcome> {
    let laid = hub.lays();
    if hub.wants < zone.from() || !laid.walked(tile) || laid.wall.contains(&tile) {
        return None;
    }
    let mut hub = hub.clone();
    hub.zones.insert(zone, tile);
    Some(Outcome { hub, built: Vec::new(), moved: Vec::new(), razed: Vec::new() })
}

/// A zone the hub is planned for too few to keep is gone at once, its
/// centre with it. What was built in it is left standing, stranded.
fn lapsed(mut hub: Hub) -> Hub {
    let wants = hub.wants;
    hub.zones.retain(|zone, _| zone.from() <= wants);
    hub
}

/// Each zone's centre left outside `hub`'s wall moved toward its hearth
/// until it is inside.
fn drawn_in(mut hub: Hub) -> Hub {
    let Some(hearth) = hub.hearth() else { return hub };
    let laid = hub.lays();
    let inside = |tile: &Tile| laid.walked(*tile) && !laid.wall.contains(tile);
    let to = flat(hearth);
    for centre in hub.zones.values_mut() {
        let from = flat(*centre);
        if let Some(tile) = (0..=64).map(|k| tile_at((from.0 + (to.0 - from.0) * k as f64 / 64.0, from.1 + (to.1 - from.1) * k as f64 / 64.0))).find(inside) {
            *centre = tile;
        }
    }
    hub
}

/// A piece of what a hub claims, weighed as it is drawn in: a thing
/// standing, or a tile left open.
#[derive(Clone)]
enum Part {
    Thing(Item),
    Open(Tile),
}

impl Part {
    fn tiles(&self) -> Vec<Tile> {
        match self {
            Part::Thing(item) => item.tiles.clone(),
            Part::Open(tile) => vec![*tile],
        }
    }
}

/// `hub` drawn in until its wall is no longer than `allowed`, planned for
/// `wants` after. Every home someone lives in is kept. Its hearth stays
/// where it stands while the wall round it, those homes and the way to each
/// is one allowed; past that it stays if it stands among the homes, and is laid
/// again beside them if not. Then what it claims is weighed a part at a
/// time: a home it lacks room without first, then what stands by the
/// order its zones come in, then open ground, each the part that
/// lengthens the wall least and of those the nearest its people. A part
/// the wall cannot hold is given up and the next tried. A home given up is
/// raised again inside the wall where it fits. What a cliff then parts from
/// the hearth is given up. A hub is never less than its hearth, room for its
/// people and the ways to them: only there is its wall left longer than
/// allowed.
fn fitted(hub: &Hub, allowed: usize, wants: u32) -> Outcome {
    let mut parts: Vec<Part> = hub.items.iter().cloned().map(Part::Thing).chain(hub.open.iter().copied().map(Part::Open)).collect();
    let mut next = hub.next;
    let of = |parts: &[Part], which: &[usize]| -> Vec<Tile> { which.iter().flat_map(|&k| parts[k].tiles()).collect() };
    let hub_of = |parts: &[Part], which: &[usize], next: u32| -> Hub {
        let mut made = Hub { wants: hub.wants, zones: hub.zones.clone(), items: Vec::new(), open: BTreeSet::new(), next, barred: hub.barred.clone(), cliffs: hub.cliffs.clone(), paths: hub.paths.clone(), gate: hub.gate };
        for &k in which {
            match &parts[k] {
                Part::Thing(item) => made.items.push(item.clone()),
                Part::Open(tile) => {
                    made.open.insert(*tile);
                }
            }
        }
        made
    };
    let land = hub.land();
    let mut kept: Vec<usize> = (0..parts.len()).filter(|&k| matches!(&parts[k], Part::Thing(item) if item.kind.houses() > 0 && item.lived() > 0)).collect();
    let heart = (0..parts.len()).find(|&k| matches!(&parts[k], Part::Thing(item) if item.kind.what == What::Hearth));
    let about = middle(&of(&parts, if kept.is_empty() { heart.as_slice() } else { &kept }));
    let wide = hub.past(&land);
    let mut moved: Vec<Moved> = Vec::new();
    let mut built: Vec<u32> = Vec::new();
    let homes = of(&parts, &kept);
    let whole = heart.is_some_and(|heart| edge(&hub.led(parts[heart].tiles()[0], &homes), PAST) <= allowed);
    let among = heart.is_some_and(|heart| {
        let now = hub_of(&parts, &kept, next);
        (kept.is_empty() || girth(&of(&parts, &[&kept[..], &[heart]].concat())) - girth(&of(&parts, &kept)) <= 1e-9) && now.fits(&parts[heart].tiles(), &[])
    });
    match heart {
        Some(heart) if whole || among => kept.push(heart),
        _ => {
            let now = hub_of(&parts, &kept, next);
            let spot = now.placed(Kind::HEARTH, about, &land, &[]).or_else(|| now.placed(Kind::HEARTH, about, &wide, &[]));
            if let Some((to, far)) = spot.map(|(seat, far)| (seat.tiles, far)) {
                match heart {
                    // A part of a hub that parted has none of its own: one is laid beside its people
                    None => {
                        parts.push(Part::Thing(Item { id: next, kind: Kind::HEARTH, tiles: to, players: 0, settlers: 0, front: None }));
                        built.push(next);
                        next += 1;
                        kept.push(parts.len() - 1);
                    }
                    Some(heart) => {
                        let from = parts[heart].tiles();
                        if !now.fits(&from, &[]) || far < apart(middle(&from), about) - 1e-9 {
                            if let Part::Thing(item) = &mut parts[heart] {
                                moved.push(Moved { id: item.id, kind: item.kind, from, to: to.clone() });
                                item.tiles = to;
                            }
                        }
                        kept.push(heart);
                    }
                }
            } else if let Some(heart) = heart {
                kept.push(heart);
            }
        }
    }
    // The ways to its homes round the cliffs between, claimed with them
    let hearth = kept.iter().find_map(|&k| match &parts[k] { Part::Thing(item) if item.kind.what == What::Hearth => Some(item.tiles[0]), _ => None });
    let ways = hearth.filter(|_| !hub.cliffs.is_empty()).map_or(Vec::new(), |hearth| hub.led(hearth, &homes));
    let need = 2 * hub.players().max(1);
    // What no longer fits beside what was moved comes down; the rest stood together and still do
    let now = hub_of(&parts, &kept, next);
    let (mut room, stood) = (now.room(), now.stood());
    let fits = |k: &usize| match &parts[*k] {
        Part::Thing(item) => now.fits_among(&stood, &item.tiles, &[]),
        Part::Open(tile) => !stood.contains_key(tile),
    };
    let (mut rest, mut gone): (Vec<usize>, Vec<usize>) = (0..parts.len()).filter(|k| !kept.contains(k)).partition(fits);
    let mut held = [of(&parts, &kept), ways.clone()].concat();
    while !rest.is_empty() {
        let hull = corners(&held);
        // Its corners alone say what is drawn round it
        held.retain(|&tile| hull.contains(&flat(tile)));
        let short = room < need;
        let mut weighed: Vec<(i32, i64, i64, usize)> = rest
            .iter()
            .map(|&k| {
                let owed = match &parts[k] {
                    Part::Thing(item) if short && item.kind.houses() > 0 => -1,
                    Part::Thing(item) => Zone::ALL.iter().position(|&zone| zone == item.kind.what.zone()).unwrap_or(0) as i32,
                    Part::Open(_) => Zone::ALL.len() as i32,
                };
                let tiles = parts[k].tiles();
                (owed, millionths(longer(&hull, &tiles.iter().map(|&tile| flat(tile)).collect::<Vec<_>>())), millionths(apart(middle(&tiles), about)), k)
            })
            .collect();
        weighed.sort();
        let mut weighed = weighed.into_iter();
        for (owed, longer, _, k) in weighed.by_ref() {
            // What the wall cannot hold is given up, and the next is tried
            let tiles = parts[k].tiles();
            held.extend(&tiles);
            if owed >= 0 && edge(&held, PAST) > allowed {
                held.truncate(held.len() - tiles.len());
                gone.push(k);
                continue;
            }
            kept.push(k);
            if let Part::Thing(item) = &parts[k] {
                room += item.kind.houses();
            }
            // One inside the outline leaves the rest weighed as they were
            if owed < 0 || longer > 0 {
                break;
            }
        }
        rest = weighed.map(|(.., k)| k).collect();
    }
    let mut out = lapsed(Hub { wants, ..hub_of(&parts, &kept, next) });
    let taken = out.stood();
    out.open.extend(ways.into_iter().filter(|tile| !taken.contains_key(tile)));
    // A home the wall could not hold is raised again inside it, the largest first
    let mut razed: Vec<u32> = Vec::new();
    let mut homes: Vec<Item> = gone.iter().filter_map(|&k| match &parts[k] { Part::Thing(item) if item.kind.houses() > 0 => Some(item.clone()), _ => None }).collect();
    homes.sort_by_key(|item| (std::cmp::Reverse(item.tiles.len()), item.id));
    let mut back: Vec<u32> = Vec::new();
    for mut home in homes {
        let Some(&centre) = out.zones.get(&Zone::Residential) else { break };
        let land = out.land();
        let Some((to, _, wrecked)) = out.seated(home.kind, flat(centre), &land, None, &[], &|_, _| true) else { continue };
        razed.extend(wrecked.iter().map(|item| item.id));
        moved.push(Moved { id: home.id, kind: home.kind, from: home.tiles.clone(), to: to.tiles.clone() });
        for tile in &to.tiles {
            out.open.remove(tile);
        }
        back.push(home.id);
        (home.tiles, home.front) = (to.tiles, Some(to.door));
        home.settlers = 0;
        out.items.push(home);
    }
    razed.extend(gone.iter().filter_map(|&k| match &parts[k] { Part::Thing(item) if !back.contains(&item.id) => Some(item.id), _ => None }));
    let mut out = out.peopled();
    // What the wall drawn in leaves past a cliff
    if !out.cliffs.is_empty() {
        let laid = out.lays();
        let parted: Vec<u32> = out.items.iter().filter(|item| item.lived() == 0 && item.kind.what != What::Hearth && !item.tiles.iter().all(|&tile| laid.walked(tile))).map(|item| item.id).collect();
        for id in parted {
            out.pull(id);
            razed.push(id);
        }
    }
    Outcome { hub: drawn_in(out.peopled()).pathed(), built, moved, razed }
}

/// Whether the grounds of two hubs touch: one walks from the one onto the
/// other. Two either side of a cliff do not.
pub fn touch(a: &Hub, b: &Hub) -> bool {
    let (ours, theirs) = (a.lays(), b.lays());
    let onto = |tile: Tile| NEAR.iter().map(|&(q, r)| (tile.0 + q, tile.1 + r)).any(|near| theirs.walked(near) && a.stepped(tile, near) && b.stepped(tile, near));
    ours.ground.iter().any(|&tile| ours.walked(tile) && (theirs.walked(tile) || onto(tile)))
}

/// What `hub` becomes once its residents defend every wall, an outcome to
/// each hub left. Where even the wall round its players' homes and the ways
/// between them is more than they defend, it parts in two between the two of those homes
/// furthest apart, each thing and each open tile going with the nearer,
/// and each part is drawn in on its own. Parts whose grounds would touch
/// are no parts, nor is one with no ground for a hearth, or with a home in it
/// its hearth has no way to but through the other.
fn parted(hub: &Hub, deep: u32) -> Vec<Outcome> {
    let homes: Vec<&Item> = hub.items.iter().filter(|item| item.players > 0).collect();
    let tiles: Vec<Tile> = homes.iter().flat_map(|item| item.tiles.iter().copied()).collect();
    if homes.len() > 1 && deep < 6 && edge(&hub.led(tiles[0], &tiles), PAST) > defended(hub) {
        let mut far: Option<(f64, Point, Point)> = None;
        for a in &homes {
            for b in &homes {
                let (one, other) = (middle(&a.tiles), middle(&b.tiles));
                if far.is_none_or(|(most, ..)| apart(one, other) > most + 1e-9) {
                    far = Some((apart(one, other), one, other));
                }
            }
        }
        if let Some((_, one, other)) = far {
            let nearer = |tiles: &[Tile]| apart(middle(tiles), one) <= apart(middle(tiles), other);
            let side = |which: bool| Hub {
                wants: hub.wants,
                zones: hub.zones.clone(),
                items: hub.items.iter().filter(|item| nearer(&item.tiles) == which).cloned().collect(),
                open: hub.open.iter().copied().filter(|&tile| nearer(&[tile]) == which).collect(),
                next: hub.next,
                barred: hub.barred.clone(),
                cliffs: hub.cliffs.clone(),
                paths: hub.paths.clone(),
                gate: hub.gate,
            };
            let parts: Vec<Outcome> = [parted(&side(true), deep + 1), parted(&side(false), deep + 1)].concat();
            let founded = parts.iter().all(|part| part.hub.hearth().is_some() && (part.hub.cliffs.is_empty() || part.hub.whole()));
            if founded && !(0..parts.len()).any(|i| (i + 1..parts.len()).any(|j| touch(&parts[i].hub, &parts[j].hub))) {
                return parts;
            }
        }
    }
    vec![fitted(hub, defended(hub), 2 * hub.players().max(1))]
}

/// `hub` drawn in until its residents defend its wall, in as many hubs as
/// that takes: an outcome to each, or none where they defend it already,
/// or where no player lives in it to draw it in round.
pub fn shrink(hub: &Hub) -> Option<Vec<Outcome>> {
    (hub.players() > 0 && hub.wall() > defended(hub)).then(|| parted(hub, 0))
}

/// `hub` planned for `want` residents. Planned for more, it claims ground
/// and nothing else: a little at a time, each piece the free ground
/// nearest any zone's centre, for as long as its wall is no longer than
/// `want` are planned, so its zones' centres are where it swells. Ground past
/// a cliff is claimed once the way round is inside that wall. Nothing
/// is built and nothing standing changes. Planned for fewer, it is drawn
/// in to that wall as [`shrink`] draws it; none where more live in it.
/// None for more than [`MOST`].
pub fn plan(hub: &Hub, want: u32) -> Option<Outcome> {
    if want > MOST {
        return None;
    }
    if want < hub.wants {
        return (hub.residents() <= want).then(|| fitted(hub, wall_for(want), want));
    }
    let most = wall_for(want);
    let mut hub = hub.clone();
    hub.wants = want;
    let centres: Vec<Point> = hub.zones.values().map(|&centre| flat(centre)).collect();
    let reach = most as f64 / 3.0;
    let span = (reach * 1.2).ceil() as i32;
    let mut seen: HashSet<Tile> = HashSet::new();
    let mut sites: Vec<(f64, Tile)> = Vec::new();
    for &(cq, cr) in hub.zones.values() {
        for a in -span..=span {
            for b in -span..=span {
                let tile = (cq + a, cr + b);
                if !seen.insert(tile) {
                    continue;
                }
                let far = centres.iter().map(|&centre| apart(centre, flat(tile))).fold(f64::INFINITY, f64::min);
                if far <= reach {
                    sites.push((far, tile));
                }
            }
        }
    }
    sites.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    // What is not clear with all of it claimed is clear with none of it
    if !hub.cliffs.is_empty() {
        let laid = hub.laid(hub.root(), &hub.claim().into_iter().chain(sites.iter().map(|(_, tile)| *tile)).collect::<Vec<_>>(), PAST);
        sites.retain(|(_, tile)| laid.clear(*tile));
    }
    // A piece of ground stands as far from the next as a home would
    let mut stood = hub.stood();
    let mut marks: Vec<Tile> = Vec::new();
    for (_, tile) in sites {
        if !hub.paths.contains_key(&tile) && hub.fits_among(&stood, &[tile], &[]) {
            stood.insert(tile, 0);
            marks.push(tile);
        }
    }
    // As many of them, nearest first, as leave the wall no longer than planned: it only grows with each
    let claim: Vec<Tile> = hub.claim().into_iter().collect();
    let around = |many: usize| {
        let mut all = claim.clone();
        all.extend(hub.claims(marks[..many].to_vec()).into_iter().filter(|tile| claim.binary_search(tile).is_err()));
        edge(&all, PAST)
    };
    let (mut held, mut over) = (0, marks.len() + 1);
    while over - held > 1 {
        let many = held + (over - held) / 2;
        if around(many) <= most {
            held = many;
        } else {
            over = many;
        }
    }
    marks.truncate(held);
    if held > 0 {
        let built = hub.stood();
        let marks = hub.claims(marks);
        hub.open.extend(marks.into_iter().filter(|tile| !built.contains_key(tile)));
    }
    Some(Outcome { hub: hub.peopled().pathed(), built: Vec::new(), moved: Vec::new(), razed: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(outcome: Option<Outcome>) -> Hub {
        outcome.expect("the change is one the rules take").hub
    }

    /// What must hold of any hub, however it came to be.
    fn sound(hub: &Hub) {
        let lie = hub.lies();
        let mut stood: HashSet<Tile> = HashSet::new();
        // Whoever is in it walks to every tile of its wall, round what stands and over no stakes
        let wall: HashSet<Tile> = lie.wall.iter().copied().collect();
        let (mut walked, mut open) = (HashSet::from([hub.hearth().unwrap()]), vec![hub.hearth().unwrap()]);
        while let Some(at) = open.pop() {
            for near in NEAR.map(|(q, r)| (at.0 + q, at.1 + r)) {
                if lie.ground.binary_search(&near).is_ok() && hub.stepped(at, near) && walked.insert(near) && !wall.contains(&near) {
                    open.push(near);
                }
            }
        }
        assert!(wall.is_subset(&walked), "every tile of the wall is walked to");
        for item in &hub.items {
            assert_eq!(item.tiles.len(), item.kind.size(), "{:?} stands on its footprint", item.kind);
            assert!(item.lived() <= item.kind.houses(), "{:?} houses no more than it has room for", item.kind);
            for tile in &item.tiles {
                assert!(stood.insert(*tile), "one thing to a tile");
                assert!(lie.ground.binary_search(tile).is_ok() && !lie.wall.contains(tile), "what stands is inside the wall");
            }
        }
        for (a, one) in hub.items.iter().enumerate() {
            for other in &hub.items[a + 1..] {
                assert!(gap(&one.tiles, &other.tiles) >= SPACE - EPS, "{:?} and {:?} stand apart", one.kind, other.kind);
            }
        }
        assert_eq!(hub.items.iter().filter(|item| item.kind.what == What::Hearth).count(), 1, "a hub has one hearth");
        assert!(hub.zones.contains_key(&Zone::Logistics), "a hub has its logistics zone");
        for &centre in hub.zones.values() {
            assert!(lie.ground.binary_search(&centre).is_ok() && !lie.wall.contains(&centre), "a zone's centre is inside the wall");
        }
        assert!(lie.gate.is_some(), "the wall is walked to from the hearth");
        assert!(hub.settlers() <= hub.takes(), "no more settlers than a hub takes");
        // Its paths are a tree from the hearth over ground nothing stands on, one to every building's front
        let hearth = hub.hearth().unwrap();
        for (&tile, &next) in &hub.paths {
            assert!(!stood.contains(&tile) && lie.ground.binary_search(&tile).is_ok(), "a path crosses open ground");
            assert!(NEAR.iter().any(|&(a, b)| (tile.0 + a, tile.1 + b) == next), "a path goes a step at a time");
            let mut at = tile;
            for _ in 0..=hub.paths.len() {
                at = if at == hearth { at } else { hub.paths[&at] };
            }
            assert_eq!(at, hearth, "every path leads to the hearth");
        }
        let ends: HashSet<Tile> = hub.gate.into_iter().chain(hub.items.iter().filter_map(|item| item.front)).collect();
        let led: HashSet<Tile> = hub.paths.values().copied().collect();
        for tile in hub.paths.keys() {
            assert!(ends.contains(tile) || led.contains(tile), "a path ends at a front or the way in");
        }
        for item in hub.items.iter().filter(|item| item.kind.building()) {
            let front = item.front.expect("a building has a front");
            assert!(doors(item.kind, &item.tiles).contains(&front), "{:?} is entered where its model says", item.kind);
            assert!(hub.paths.contains_key(&front), "{:?} opens on a path", item.kind);
        }
    }

    /// A building is entered where the model that stands for it says,
    /// from a tile beside it however it lies, and lies on the footprint
    /// that model is built on.
    #[test]
    fn a_building_is_entered_where_its_model_says() {
        for level in 1..=SIZES.len() as u8 {
            for what in [What::Home, What::Store, What::Market] {
                let kind = Kind { what, level };
                if let Some(fixture) = kind.fixture() {
                    assert_eq!(shape(kind.size()), fixture.tiles(), "{fixture:?} and its footprint are one");
                }
                for seat in lying(kind, &[(5, -9), (40, 3)]) {
                    assert!(round(&seat.tiles).contains(&seat.door), "{kind:?} is entered from beside itself");
                    if let Some(fixture) = kind.fixture() {
                        let (first, turn) = fixture.lies(&seat.tiles, Some(seat.door)).expect("its model lies as it does");
                        assert_eq!(fixture.opens(first, turn), seat.door, "{fixture:?} opens where the plan has its front");
                    }
                }
            }
        }
        assert_eq!(doors(Kind::first(What::Home), &[(4, 4)]).len(), 6, "a tent turns to open any of six ways");
    }

    /// A building raised opens on a path that runs clear of the others,
    /// and the next is raised a tile back from a path while one has room.
    #[test]
    fn a_path_comes_to_every_front() {
        let mut hub = done(plan(&camp((0, 0)), 12));
        hub.gate = hub.lies().gate;
        hub = hub.pathed();
        for _ in 0..12 {
            let before = hub.clone();
            hub = done(raise(&hub, What::Home));
            sound(&hub);
            for (tile, next) in &before.paths {
                assert_eq!(hub.paths.get(tile), Some(next), "a path laid stays where it lies");
            }
        }
        let beside: usize = hub.items.iter().filter(|item| item.kind.building()).map(|item| round(&item.tiles).iter().filter(|tile| Some(**tile) != item.front && hub.paths.contains_key(tile)).count()).sum();
        assert!(beside * 4 < hub.paths.len(), "paths run clear of the buildings they pass: {beside} tiles of {} beside one", hub.paths.len());
        let grown = done(upgrade(&hub, homes(&hub)[0]));
        sound(&grown);
    }

    fn homes(hub: &Hub) -> Vec<u32> {
        hub.items.iter().filter(|item| item.kind.houses() > 0).map(|item| item.id).collect()
    }

    /// A camp with the homes its plan has room for raised.
    fn housed(mut hub: Hub) -> Hub {
        while hub.room() < hub.wants {
            let Some(more) = raise(&hub, What::Home) else { break };
            hub = more.hub;
        }
        hub
    }

    /// A camp is its hearth alone, on the wall a hub for two is planned
    /// to, and that ground takes four things raised round the hearth
    /// without the wall moving.
    #[test]
    fn a_camp_is_its_hearth_on_ground_for_four() {
        let camp = camp((3, -3));
        sound(&camp);
        assert_eq!(camp.items.len(), 1);
        assert_eq!(camp.residents(), 0);
        let wall = camp.lies().wall.len();
        assert_eq!(wall, wall_for(CAMP));
        assert_eq!(defended(&camp), 0);
        let mut hub = camp;
        for what in [What::Post, What::Home, What::Wagon, What::Store] {
            hub = done(raise(&hub, what));
            sound(&hub);
            assert_eq!(hub.lies().wall.len(), wall, "a camp's ground takes its {what:?}");
        }
    }

    /// A hub planned for four has ground for a post, a wagon, a store and
    /// four homes.
    #[test]
    fn a_hub_for_four_takes_four_homes() {
        let mut hub = done(plan(&camp((0, 0)), 4));
        let wall = hub.lies().wall.len();
        assert!(wall <= wall_for(4));
        for what in [What::Post, What::Wagon, What::Store, What::Home, What::Home, What::Home, What::Home] {
            hub = done(raise(&hub, what));
        }
        sound(&hub);
        assert_eq!(hub.lies().wall.len(), wall);
    }

    /// No settler comes before a hitching post stands. Then one comes for
    /// the post once it has a home, and one more for each player.
    #[test]
    fn settlers_come_for_the_post_and_for_each_player() {
        let mut hub = done(raise(&camp((0, 0)), What::Home));
        assert_eq!(hub.settlers(), 0);
        hub = done(raise(&hub, What::Post));
        assert_eq!(hub.settlers(), 1);
        hub = housed(done(plan(&hub, 4)));
        let open = hub.items.iter().find(|item| item.kind.houses() > 0 && item.lived() == 0).unwrap().id;
        hub = done(lodge(&hub, open, false));
        assert_eq!((hub.players(), hub.settlers()), (1, 2));
        hub = done(lodge(&hub, open, true));
        assert_eq!((hub.players(), hub.settlers()), (0, 1));
        sound(&hub);
    }

    /// A player puts a settler out of a home only where another home has
    /// room for that settler.
    #[test]
    fn a_player_displaces_a_settler_only_with_room_elsewhere() {
        let hub = done(raise(&done(raise(&camp((0, 0)), What::Post)), What::Home));
        let first = homes(&hub)[0];
        assert_eq!(hub.item(first).unwrap().settlers, 1);
        assert!(lodge(&hub, first, false).is_none());
        let roomier = done(raise(&done(plan(&hub, 4)), What::Home));
        let moved = done(lodge(&roomier, first, false));
        assert_eq!(moved.item(first).unwrap().settlers, 0);
        // Two homes of one: the player in the first, the settler in the other, and no room for the player's own settler
        assert_eq!((moved.players(), moved.settlers()), (1, 1));
        assert!(lodge(&moved, first, false).is_none());
        sound(&moved);
    }

    /// The wall a hub is planned to grows with its residents, less for
    /// each as they grow, and planning for more builds nothing: it claims
    /// ground out to that wall and no further.
    #[test]
    fn planning_for_more_claims_ground_and_builds_nothing() {
        assert_eq!(wall_for(0), 0);
        let camp = camp((0, 0));
        for n in [3, 4, 10, 27, 50] {
            let (most, less) = (wall_for(n), wall_for(n - 1));
            assert!(most > less);
            assert!((most as f64 / n as f64) < less as f64 / (n - 1) as f64);
            let planned = done(plan(&camp, n));
            assert_eq!(planned.items, camp.items);
            let wall = planned.lies().wall.len();
            assert!(wall <= most && wall + 4 >= most, "planned for {n}: a wall of {wall}, planned {most}");
            sound(&planned);
        }
    }

    /// A building goes up in its own zone, and none before its zone is
    /// placed. A zone is placed once the hub is planned for enough, on any
    /// tile inside the wall, and placing it changes nothing standing.
    #[test]
    fn a_building_is_raised_in_its_own_zone() {
        let small = housed(done(plan(&camp((0, 0)), Zone::Market.from() - 1)));
        assert!(zone(&small, Zone::Market, (2, 0)).is_none());
        assert!(raise(&small, What::Market).is_none());
        let hub = housed(done(plan(&camp((0, 0)), 20)));
        let moved = done(zone(&hub, Zone::Logistics, (2, 0)));
        assert_eq!((moved.zones[&Zone::Logistics], moved.hearth()), ((2, 0), hub.hearth()), "the logistics zone is moved as any other, and the hearth stays");
        assert_eq!(moved.clone().peopled().zones[&Zone::Logistics], (2, 0), "and stays where it was put");
        let wall = hub.lies().wall[0];
        assert!(zone(&hub, Zone::Market, wall).is_none());
        let zoned = done(zone(&hub, Zone::Market, (4, -2)));
        assert_eq!(zoned.items, hub.items);
        let built = raise(&zoned, What::Market).unwrap();
        let shop = built.hub.item(built.built[0]).unwrap();
        assert!(built.hub.in_zone(Zone::Market, shop.tiles[0]));
        assert!(!built.hub.stranded(shop));
        sound(&built.hub);
    }

    /// Every building is upgraded through the same footprints and comes
    /// down through them again, and an upgrade or a downgrade never
    /// lengthens the wall where the hub has room.
    #[test]
    fn every_building_grows_by_the_same_footprints() {
        let mut hub = housed(done(plan(&camp((0, 0)), 40)));
        hub = done(zone(&hub, Zone::Market, (0, 0)));
        let built = raise(&hub, What::Market).unwrap();
        let shop = built.built[0];
        hub = built.hub;
        let wall = hub.lies().wall.len();
        for size in &SIZES[1..] {
            hub = done(upgrade(&hub, shop));
            assert_eq!(hub.item(shop).unwrap().tiles.len(), *size);
            assert!(hub.lies().wall.len() <= wall);
            sound(&hub);
        }
        assert!(upgrade(&hub, shop).is_none());
        for size in SIZES[..SIZES.len() - 1].iter().rev() {
            hub = done(downgrade(&hub, shop));
            assert_eq!(hub.item(shop).unwrap().tiles.len(), *size);
            sound(&hub);
        }
        hub = done(downgrade(&hub, shop));
        assert!(hub.item(shop).is_none());
        assert!(hub.hearth().and_then(|tile| hub.on(tile)).is_some_and(|hearth| upgrade(&hub, hearth.id).is_none() && downgrade(&hub, hearth.id).is_none()));
    }

    /// A home upgraded takes in lesser homes while it has the room theirs
    /// gave: the hub houses no fewer, puts no one out, and has open ground
    /// it had not.
    #[test]
    fn an_upgrade_houses_as_many_on_less_ground() {
        let mut hub = housed(done(plan(&done(raise(&camp((0, 0)), What::Post)), 12)));
        for id in homes(&hub).into_iter().take(4) {
            if let Some(lodged) = lodge(&hub, id, false) {
                hub = lodged.hub;
            }
        }
        let (people, room, open, wall) = (hub.residents(), hub.room(), hub.open.len(), hub.lies().wall.len());
        let first = homes(&hub)[0];
        let grown = upgrade(&hub, first).unwrap();
        assert!(!grown.razed.is_empty(), "a lesser home is taken in");
        assert_eq!(grown.hub.players(), hub.players());
        assert!(grown.hub.residents() >= people.min(grown.hub.room()) && grown.hub.room() >= room);
        assert!(grown.hub.open.len() > open);
        assert_eq!(grown.hub.lies().wall.len(), wall);
        sound(&grown.hub);
        let full = grown.hub.item(first).unwrap();
        let mut packed = grown.hub.clone();
        let at = packed.items.iter().position(|item| item.id == first).unwrap();
        packed.items[at].settlers = 0;
        packed.items[at].players = full.kind.houses();
        assert!(downgrade(&packed, first).is_none(), "a full home is not downgraded under its players");
    }

    /// Nothing is planned on a barred tile, and nothing on both of two
    /// tiles with a cliff between them: a thing raised or upgraded goes
    /// round them, or is not planned at all.
    #[test]
    fn a_plan_goes_round_what_the_ground_bars() {
        let hub = done(plan(&camp((0, 0)), 4));
        let first = done(raise(&hub, What::Home)).items.last().unwrap().tiles[0];
        let barred = Hub { barred: BTreeSet::from([first]), ..hub.clone() };
        let moved = done(raise(&barred, What::Home)).items.last().unwrap().tiles[0];
        assert_ne!(moved, first);
        assert_eq!(site(&hub, What::Home, first, |_| true), Some(first));
        assert!(site(&barred, What::Home, first, |_| true).is_some_and(|at| raise_at(&barred, What::Home, at).is_some()), "a tile shown is one it is raised on");
        assert_eq!(raise_at(&barred, What::Home, first), None);
        // A home raised, then every pair of tiles about it parted by a cliff: it has nowhere to grow
        let homed = done(raise(&hub, What::Home));
        let home = homed.items.last().unwrap().clone();
        assert!(upgrade(&homed, home.id).is_some());
        let at = home.tiles[0];
        let about: Vec<Tile> = (-3..=3).flat_map(|q| (-3..=3).map(move |r| (at.0 + q, at.1 + r))).collect();
        let cliffs = about.iter().flat_map(|&a| NEAR.iter().map(move |&(q, r)| (a, (a.0 + q, a.1 + r)))).filter(|(a, b)| a < b).map(|pair| (pair, Cliff::Climbed)).collect();
        assert_eq!(upgrade(&Hub { cliffs, ..homed.clone() }, home.id), None, "no footprint lies either side of a cliff");
    }

    /// What is climbed in these tests.
    const MOST: i32 = 4;

    /// The ground within 90 tiles, each tile at the level `level` says.
    fn ground(level: impl Fn(Tile) -> i32) -> BTreeMap<(Tile, Tile), Cliff> {
        cliffs((-90..=90).flat_map(|q| (-90..=90).map(move |r| (q, r))), |tile| Some(level(tile)), MOST)
    }

    /// A camp on `cliffs`, planned for `want`, its way in and its paths
    /// placed.
    fn planned(cliffs: &BTreeMap<(Tile, Tile), Cliff>, want: u32) -> Hub {
        let hub = camp_on((0, 0), cliffs.clone());
        let hub = if want > CAMP { done(plan(&hub, want)) } else { hub };
        Hub { gate: hub.lies().gate, ..hub }.pathed()
    }

    /// A cliff is sheer where it is higher than anything climbs, and not where
    /// it is the side of a gap a tile wide whose far side stands about as
    /// high, however deep.
    #[test]
    fn a_cliff_is_sheer_where_nothing_wild_gets_over_it() {
        let between = |levels: [i32; 4], a: i32| {
            let all = cliffs((0..4).map(|q| (q, 0)), |(q, r)| (r == 0).then(|| levels.get(q as usize).copied()).flatten(), MOST);
            all.get(&((a, 0), (a + 1, 0))).copied()
        };
        assert_eq!([1, 2, MOST, MOST + 1, 40].map(|up| between([0, 0, up, up], 1)), [None, Some(Cliff::Climbed), Some(Cliff::Climbed), Some(Cliff::Sheer), Some(Cliff::Sheer)]);
        assert_eq!([between([20, 20, 0, 20], 1), between([20, 0, 20, 20], 1)], [Some(Cliff::Climbed); 2], "a gap a tile wide is leapt from either side");
        assert_eq!(between([20, 20, 0, 0], 1), Some(Cliff::Sheer), "one two wide is not");
        assert_eq!(between([20, 20, 0, 10], 1), Some(Cliff::Sheer), "nor is one to ground far lower");
    }

    /// A hub at the foot of a cliff that runs on without end, or at its top,
    /// holds no ground past it. Nothing stands nearer the cliff than a wall,
    /// and stakes stand along it only where something wild gets over it.
    #[test]
    fn a_hub_stops_at_a_cliff() {
        let (side, high) = (5, MOST + 1);
        for (up, sheer) in [(high, true), (-high, true), (high - 1, false), (1 - high, false)] {
            let hub = planned(&ground(|(q, _)| if q > side { up } else { 0 }), 40);
            sound(&hub);
            let lie = hub.lies();
            assert!(lie.ground.iter().all(|&(q, _)| q <= side), "{up}: its ground stops at the cliff");
            assert!(lie.rim.iter().any(|&(q, _)| q == side), "{up}: and comes to it");
            let along: Vec<Tile> = lie.rim.iter().copied().filter(|&(q, r)| q == side && lie.rim.contains(&(q, r - 1)) && lie.rim.contains(&(q, r + 1))).collect();
            assert!(along.len() > 4 && along.iter().all(|tile| lie.wall.contains(tile) != sheer), "{up}: stakes stand along it where it is climbed alone");
            let near = hub.claim().into_iter().chain(lie.buildable).map(|tile| (-90..=90).map(|r| apart(flat(tile), flat((side + 1, r)))).fold(f64::INFINITY, f64::min)).fold(f64::INFINITY, f64::min);
            assert!(near > PAST, "{up}: nothing stands nearer the cliff than {near:.2}");
            assert!(hub.wall() <= wall_for(40) && hub.wall() + 6 >= wall_for(40), "{up}: it is planned as long a wall, cliff and stakes together");
            let homes = housed(hub);
            sound(&homes);
            assert!(homes.items.iter().all(|item| item.tiles.iter().all(|&(q, _)| q <= side)));
        }
    }

    /// A cliff a walk goes round stops a small hub, and is inside a larger
    /// one: the hub holds the ground above and below it, no stakes stand
    /// along it, what is built stands close by it, and nothing across it.
    #[test]
    fn a_hub_grows_above_and_below_a_cliff_it_goes_round() {
        let cliff = ground(|(q, r)| if q > 4 && (-9..=9).contains(&(r + q / 2)) { 9.min((q - 4) * 9).max(0) } else if q > 4 { (q - 4).min(9) } else { 0 });
        let foot = |hub: &Hub| hub.lies().ground.iter().any(|&(q, r)| q == 5 && r == -2);
        let (small, large) = (planned(&cliff, CAMP), planned(&cliff, 200));
        for hub in [&small, &large] {
            sound(hub);
        }
        assert!(!foot(&small) && foot(&large), "the way round is inside the larger one's wall alone");
        let lie = large.lies();
        let beside = |&(q, r): &Tile| (q == 4 || q == 5) && (r + q / 2).abs() < 4;
        assert!(!lie.rim.iter().any(|tile| beside(tile)), "the cliff is no edge of it");
        assert!(lie.buildable.iter().any(|tile| beside(tile)), "and what is built comes up to it");
        let mut hub = large;
        for _ in 0..60 {
            hub = done(raise(&hub, What::Home));
        }
        sound(&hub);
        for id in homes(&hub).into_iter().step_by(7) {
            hub = upgrade(&hub, id).map_or(hub, |up| up.hub);
        }
        sound(&hub);
        for item in &hub.items {
            assert!(item.tiles.iter().all(|&a| item.tiles.iter().all(|&b| hub.stepped(a, b))), "{:?} stands on one side of it", item.kind);
        }
    }

    /// A crag the ground goes all the way round is inside the hub though
    /// nothing walks up it: it is no edge, and nothing is claimed or built
    /// on it.
    #[test]
    fn a_crag_a_hub_goes_round_is_inside_it() {
        let crag = |(q, r): Tile| qrz::hex_distance((q, r), (8, -4)) <= 1;
        let hub = planned(&ground(|tile| if crag(tile) { 20 } else { 0 }), 40);
        sound(&hub);
        let lie = hub.lies();
        assert_eq!(lie.rim, lie.wall);
        assert!(lie.ground.iter().filter(|tile| crag(**tile)).count() == 7 && !lie.rim.iter().any(|&tile| qrz::hex_distance(tile, (8, -4)) <= 2));
        assert!(!hub.claim().into_iter().any(crag) && !lie.buildable.iter().any(|&tile| crag(tile)));
        assert!(lie.buildable.iter().any(|&tile| qrz::hex_distance(tile, (8, -4)) == 2), "what is built comes up to it");
    }

    /// Two hubs either side of a cliff do not touch, and two as near on open
    /// ground do.
    #[test]
    fn hubs_either_side_of_a_cliff_stay_apart() {
        let cliff = ground(|(q, _)| if q > 5 { 9 } else { 0 });
        let hubs = |cliffs: &BTreeMap<(Tile, Tile), Cliff>| [(0, 0), (9, 0)].map(|tile| camp_on(tile, cliffs.clone()));
        let [below, above] = hubs(&cliff);
        assert!(!touch(&below, &above) && !touch(&above, &below));
        let [one, other] = hubs(&BTreeMap::new());
        assert!(touch(&one, &other) && touch(&other, &one));
    }

    /// Drawn in, a hub keeps every home someone lives in with the way to it
    /// round a cliff, and gives up what else is left past one.
    #[test]
    fn a_hub_drawn_in_keeps_the_way_to_its_homes() {
        let cliff = ground(|(q, r)| if q > 4 && (-9..=9).contains(&(r + q / 2)) { 9.min((q - 4) * 9).max(0) } else if q > 4 { (q - 4).min(9) } else { 0 });
        let mut hub = done(raise(&planned(&cliff, 200), What::Post));
        for at in [(8, -4), (8, 0), (0, 4), (0, -4)] {
            let tile = site(&hub, What::Home, at, |_| true).unwrap();
            hub = done(raise_at(&hub, What::Home, tile));
        }
        let far = hub.items.iter().find(|item| item.kind.what == What::Home && item.tiles[0].0 > 4 && item.settlers == 0).expect("a home above the cliff").id;
        hub = done(lodge(&hub, far, false));
        let parts = shrink(&hub).expect("a wall too long is drawn in");
        assert_eq!(parts.iter().map(|part| part.hub.players()).sum::<u32>(), 1);
        for part in &parts {
            sound(&part.hub);
            assert!(part.hub.whole());
        }
    }

    /// Nothing is raised on the one tile a walk from the hearth goes out
    /// by, or the paths to what lies past it: a wood shuts the hearth in
    /// but for that tile, and the way in is past it.
    #[test]
    fn no_change_cuts_a_way_off() {
        let open = (2, 0);
        let ring: BTreeSet<Tile> = (-2..=2).flat_map(|q: i32| (-2..=2).map(move |r| (q, r))).filter(|&at| qrz::hex_distance((0, 0), at) == 2 && at != open).collect();
        let hub = Hub { barred: ring.clone(), ..done(plan(&camp((0, 0)), 12)) };
        let hub = Hub { gate: hub.lies().gate, ..hub }.pathed();
        assert!(hub.gate.is_some_and(|gate| hub.paths.contains_key(&gate)) && hub.paths.contains_key(&open));
        let unlaid = Hub { paths: BTreeMap::new(), items: hub.items.iter().filter(|item| item.kind == Kind::HEARTH).cloned().collect(), ..hub.clone() };
        let shut = with(&unlaid, Kind::first(What::Home), &Seat { tiles: vec![open], door: (1, 0) }).hub;
        assert!(shut.lies().gate.is_none() && shut.cuts(&hub), "the wood and the home shut the hearth in");
        let mut hub = hub;
        for _ in 0..4 {
            hub = done(raise(&hub, What::Home));
            assert!(hub.items.iter().filter_map(|item| item.front).all(|front| hub.paths.contains_key(&front)), "each opens on a path");
        }
        assert!(Hub { barred: ring.into_iter().chain([open]).collect(), ..hub }.lies().gate.is_none());
    }

    /// A zone the hub is planned for too few to keep is gone at once and
    /// what stood in it stays, stranded: never upgraded, no more of its
    /// kind raised, and it comes down only by hand or for a building no
    /// open ground takes. A building left outside its zone when the centre
    /// moves is stranded the same, until the centre comes back.
    #[test]
    fn a_building_outside_its_zone_is_stranded() {
        let from = Zone::Market.from();
        let hub = housed(done(plan(&camp((0, 0)), from)));
        let built = raise(&done(zone(&hub, Zone::Market, (2, 0))), What::Market).unwrap();
        let (shop, hub) = (built.built[0], built.hub);
        let down = plan(&hub, from - 1).unwrap();
        assert!(!down.hub.zones.contains_key(&Zone::Market));
        assert!(down.razed.is_empty() && down.moved.is_empty());
        let stood = down.hub.item(shop).unwrap();
        assert!(down.hub.stranded(stood));
        assert!(raise(&down.hub, What::Market).is_none() && upgrade(&down.hub, shop).is_none());
        sound(&down.hub);
        let (mut now, mut spared, mut fell) = (down.hub.clone(), 0, false);
        while let Some(more) = raise(&now, What::Home) {
            fell = more.razed.contains(&shop);
            now = more.hub;
            sound(&now);
            if fell {
                break;
            }
            spared += 1;
        }
        assert!(fell && spared > 0, "a stranded building comes down for a home only once the open ground is gone");
        assert!(downgrade(&down.hub, shop).is_some());

        let lie = hub.lies();
        let far = lie.ground.iter().copied().filter(|tile| !lie.wall.contains(tile)).min_by(|a, b| flat(*a).0.total_cmp(&flat(*b).0)).unwrap();
        let away = done(zone(&hub, Zone::Market, far));
        assert_eq!(away.item(shop), hub.item(shop));
        if !away.in_zone(Zone::Market, away.item(shop).unwrap().tiles[0]) {
            assert!(away.stranded(away.item(shop).unwrap()) && upgrade(&away, shop).is_none());
            let back = done(zone(&away, Zone::Market, (2, 0)));
            assert!(!back.stranded(back.item(shop).unwrap()));
        }
    }

    /// A hub with no room left refuses a home. Homes raised outside the
    /// residential zone for want of room in it stand empty and stranded,
    /// and none of them comes down for another that would stand the same.
    #[test]
    fn a_full_hub_refuses_a_home() {
        let hub = housed(done(plan(&camp((0, 0)), 20)));
        let lie = hub.lies();
        let far = lie.ground.iter().copied().filter(|tile| !lie.wall.contains(tile)).min_by(|a, b| flat(*a).0.total_cmp(&flat(*b).0)).unwrap();
        let mut hub = done(zone(&hub, Zone::Market, far));
        let mut raised = 0;
        while let Some(more) = raise(&hub, What::Home) {
            assert!(more.razed.is_empty(), "no home comes down for a home");
            hub = more.hub;
            raised += 1;
            assert!(raised < 200, "a hub of this size is full long before");
        }
        assert!(hub.items.iter().any(|item| item.kind.what == What::Home && hub.stranded(item)), "its homes spilled past their zone");
        sound(&hub);
    }

    /// Planned for one fewer, a hub gives up ground and nothing else:
    /// nothing moves and no home someone lives in comes down.
    #[test]
    fn planned_for_fewer_a_hub_keeps_what_stands() {
        let mut hub = housed(done(plan(&done(raise(&camp((0, 0)), What::Post)), 12)));
        for id in homes(&hub).into_iter().take(3) {
            if let Some(lodged) = lodge(&hub, id, false) {
                hub = lodged.hub;
            }
        }
        for want in (hub.residents().max(CAMP)..12).rev() {
            let lived = hub.items.iter().filter(|item| item.lived() > 0).count();
            let (people, wall) = (hub.residents(), hub.lies().wall.len());
            let down = plan(&hub, want).expect("a hub is planned for as few as live in it");
            assert!(down.moved.is_empty(), "planned for {want}, nothing moves");
            assert!(down.hub.items.iter().filter(|item| item.lived() > 0).count() >= lived);
            assert_eq!(down.hub.residents(), people);
            assert!(down.hub.lies().wall.len() <= wall);
            hub = down.hub;
            sound(&hub);
        }
        assert!(plan(&hub, hub.residents().saturating_sub(1)).is_none() || hub.residents() == 0);
    }

    /// A post outside its zone is not abandoned: an upgrade beside it
    /// leaves the hub its post, and with it its settlers.
    #[test]
    fn a_post_outside_its_zone_is_not_taken_down_for_a_home() {
        let mut hub = done(raise(&done(raise(&camp((0, 0)), What::Post)), What::Home));
        let post = hub.items.iter().find(|item| item.kind.what == What::Post).unwrap().clone();
        hub.zones.insert(Zone::Residential, post.tiles[0]);
        assert!(hub.stranded(&post) && !hub.derelict(&post));
        for id in homes(&hub) {
            assert!(upgrade(&hub, id).is_none_or(|raised| raised.hub.items.iter().any(|item| item.kind.what == What::Post)));
        }
    }

    /// Most of its players gone, a hub draws in round those left: no
    /// player is put out, its wall is one they defend or the hub is at its
    /// least, and the same hub asked twice is drawn in the same.
    #[test]
    fn a_hub_draws_in_to_what_its_residents_defend() {
        let mut hub = housed(done(plan(&done(raise(&camp((0, 0)), What::Post)), 40)));
        let lived = homes(&hub);
        for &id in lived.iter().step_by(9).take(2) {
            if let Some(lodged) = lodge(&hub, id, false) {
                hub = lodged.hub;
            }
        }
        assert!(hub.lies().wall.len() > defended(&hub));
        let parts = shrink(&hub).expect("a wall too long is drawn in");
        assert_eq!(parts.iter().map(|part| part.hub.players()).sum::<u32>(), hub.players());
        for part in &parts {
            sound(&part.hub);
            let least = part.hub.open.is_empty() && part.hub.room() <= 2 * part.hub.players().max(1);
            assert!(part.hub.lies().wall.len() <= defended(&part.hub) || least);
        }
        assert_eq!(shrink(&hub), Some(parts));
        assert!(shrink(&camp((0, 0))).is_none());
    }
}
