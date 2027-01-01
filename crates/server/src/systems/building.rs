//! Building: a player spends its bag's wood or stone on the tile it
//! faces, works, and a construct stands there. Taking its own construct
//! down is the same work, and lays what it was built of as a pile.
//! A hearth founds a hub ([`Hubs`]): it is laid on the tile faced, on no
//! hub's ground, and no settler comes to it until a player raises its
//! hub a hitching post ([`Camps`]). A player raises a hub's post and its
//! first tents by hand ([`Job::Raise`]), on a tile the hub's rules take;
//! once the hub has a residential planner, tents are the planner's. What
//! is raised for a hub is the hub's, and no player takes it down. Where a
//! player returns and where it lives are two things: G on a hub's hearth
//! makes it where the player returns, whoever it is, as laying one does
//! for its builder; G on a tent with room makes it the player's home,
//! and the player lives in the hub from then, the hearth its builder
//! laid the hub's.

use std::collections::HashMap;

use bevy::prelude::*;
use common::{
    building::{self, Construct, Fixture, Kind, Raised},
    gathering::Activity,
    network::Identity,
};
use common_bevy::{
    components::{equipment::Inventory, heading::Heading, position::Position, Home, Lives, Loc},
    hubs::{HubId, Hubs},
    plan::{self, What, Zone},
    message::{Do, Event, Try},
    moment::Moment,
    plugins::nntree::NNTree,
};
use qrz::Qrz;

use crate::resources::islands::Islands;
use crate::systems::{
    characters::Character,
    dens::Dens,
    economy::{Cause, Holder, Moved},
    gathering::{Clock, Ground, Hands, Piles, Spilled, Task, Working},
    haul::{totals, Depots},
    settlers::{camp_of, carry, levels, parked, survey, what_of, Camps, Settling},
};

/// Whose a construct is: the player's who built it, or its hub's,
/// through the camp round the hearth on that tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Owner {
    Player(Identity),
    Camp(i32, i32),
}

/// A construct's record: whose it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Built {
    pub by: Owner,
}

/// Every construct standing, by its tile. The tile's cover says what it
/// is; this says whose.
#[derive(Resource, Default)]
pub struct Constructs(HashMap<(i32, i32), Built>);

impl Constructs {
    pub fn on(&self, tile: (i32, i32)) -> Option<Built> {
        self.0.get(&tile).copied()
    }

    /// Lays the record of a construct kept from an earlier run, where the
    /// tile has none.
    pub fn recall(&mut self, tile: (i32, i32), built: Built) {
        self.0.entry(tile).or_insert(built);
    }

    /// Records the construct that came to stand on `tile`, or whose the
    /// one standing there now is.
    pub fn raise(&mut self, tile: (i32, i32), built: Built) {
        self.0.insert(tile, built);
    }

    /// The tile of every construct that is a camp's, with the hearth
    /// that camp is known by.
    pub fn of_camps(&self) -> impl Iterator<Item = ((i32, i32), (i32, i32))> + '_ {
        self.0.iter().filter_map(|(&tile, built)| match built.by {
            Owner::Camp(q, r) => Some((tile, (q, r))),
            Owner::Player(_) => None,
        })
    }

    /// What stood on `tile` came down.
    pub fn fell(&mut self, tile: (i32, i32)) {
        self.0.remove(&tile);
    }
}

/// What a player is at work on, on the tile it faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Job {
    Build(Construct),
    TakeDown,
    /// A fixture raised for the hub that holds the tile.
    Raise(Fixture),
}

/// Why a job cannot be done.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Refusal {
    /// The map holds no tile the player faces within a step of its own.
    NoTile,
    /// The tile cannot take the construct.
    NoRoom,
    /// The bag does not hold what the construct takes.
    NoMaterials,
    /// An actor stands where the construct would.
    Occupied,
    /// A den stands on the ground a founding hearth would hold.
    Den,
    /// A hub holds the ground a hearth's camp would, or would touch it, or
    /// cliffs leave a camp too little of it.
    Held,
    /// No construct stands there to take down.
    Nothing,
    /// The construct is another player's.
    NotYours,
    /// The hub's rules do not take the fixture there, or it is not a
    /// player's to raise.
    NoPlace,
}

/// The tile a player on `loc` facing `heading` builds on or takes down
/// from: the one its heading is nearest.
fn faced(loc: Qrz, heading: Heading) -> (i32, i32) {
    let dir = heading.hex_dir();
    (loc.q + dir.q, loc.r + dir.r)
}

/// How far round a hearth its camp holds the ground, in tiles.
const CAMP_REACH: i32 = (plan::SPACE + plan::PAST) as i32;

/// How far from where it stands a player places a fixture, in tiles: as
/// far as it is shown where one would stand.
pub const RAISE_REACH: i32 = 6;

/// How far from what it placed a player goes before that is let go, in tiles,
/// and how long it has stood by it when it begins to work on it.
const PLACED_REACH: f32 = 14.0;
const STILL: std::time::Duration = std::time::Duration::from_millis(150);

/// Whether an actor stands on tile `(q, r)`, whose ground is at `z`.
pub(crate) fn occupied(nntree: &NNTree, (q, r): (i32, i32), z: i32) -> bool {
    nntree.within_tiles(Loc::new(Qrz { q, r, z: z + 1 }), 3).any(|near| (near.loc.q, near.loc.r) == (q, r))
}

/// What building and taking down read and change.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Site<'w, 's> {
    pub(crate) ground: Ground<'w, 's>,
    pub(crate) writer: MessageWriter<'w, Do>,
    pub(crate) constructs: ResMut<'w, Constructs>,
    pub(crate) hubs: ResMut<'w, Hubs>,
    piles: ResMut<'w, Piles>,
    dens: Res<'w, Dens>,
    pub(crate) nntree: Res<'w, NNTree>,
    pub(crate) moved: MessageWriter<'w, Moved>,
    spilled: MessageWriter<'w, Spilled>,
    pub(crate) islands: Res<'w, Islands>,
    clock: Clock<'w>,
}

/// Where one that returns to or lives on `tile` stands: the ground the
/// world has there, whether or not the map holds it.
fn stood(islands: &Islands, tile: (i32, i32)) -> Qrz {
    Qrz { q: tile.0, r: tile.1, z: islands.ground_at(tile.0, tile.1).z + 1 }
}

impl Site<'_, '_> {
    /// Tells the hubs how the ground lies that a camp round a hearth on `tile`
    /// would take, where that is what `job` lays.
    fn told(&mut self, tile: (i32, i32), job: Job) {
        if matches!(job, Job::Build(Construct { kind: Kind::Hearth, .. })) {
            let levels = levels(self, tile, plan::CAMPED);
            self.hubs.told(levels);
        }
    }

    /// The hub a player standing at `loc` raises a fixture for when it
    /// names `tile`: the one that holds that tile, or else its own ground.
    fn raised_for(&self, loc: Qrz, tile: (i32, i32)) -> Option<HubId> {
        self.hubs.holding(tile).or_else(|| self.hubs.holding((loc.q, loc.r)))
    }

    /// Fills `tile` with what is raised there, its cover `cover` from then:
    /// what lay on it lies on the ground round it.
    pub(crate) fn fill(&mut self, tile: (i32, i32), cover: common::Cover) {
        if let Some(ground) = self.ground.open(tile.0, tile.1) {
            let held: Vec<_> = self.piles.taken_up(ground).into_iter().map(|(slot, lot)| (lot, Holder::Pile(ground, slot))).collect();
            if !held.is_empty() {
                self.spilled.write(Spilled { at: ground + Qrz::Z, held, cause: Cause::Build });
            }
        }
        self.ground.set(&mut self.writer, tile.0, tile.1, cover);
    }

    /// Where a player standing at `loc` raises `fixture` when it names
    /// `tile`: the tile nearest that one, of those the hub holding either
    /// takes the fixture on, the ground takes it on, and the player
    /// reaches. None where there is none.
    fn snapped(&self, loc: Qrz, tile: (i32, i32), fixture: Fixture) -> Option<(i32, i32)> {
        let hub = self.raised_for(loc, tile)?;
        let takes = |at: (i32, i32)| qrz::hex_distance((loc.q, loc.r), at) <= RAISE_REACH && self.ground.cover(at.0, at.1).is_some_and(|cover| fixture.begun(cover).is_some());
        self.hubs.site(hub, what_of(fixture)?, tile, takes)
    }

    /// Tile `tile`'s cover as `who`, standing at `loc`, would leave it by
    /// `job`, or why it cannot.
    fn planned(&self, who: Identity, loc: Qrz, tile: (i32, i32), job: Job, bag: &Inventory) -> Result<common::Cover, Refusal> {
        let near = if matches!(job, Job::Raise(_)) { RAISE_REACH } else { 1 };
        let (z, cover) = self.ground.lies(tile.0, tile.1).filter(|&(z, _)| (z + 1 - loc.z).abs() <= near).ok_or(Refusal::NoTile)?;
        match job {
            Job::Raise(fixture) => {
                if qrz::hex_distance((loc.q, loc.r), tile) > RAISE_REACH {
                    return Err(Refusal::NoTile);
                }
                // Any larger home is one a planner makes of a tent
                let first = |what: &What| plan::Kind::first(*what).fixture() == Some(fixture);
                let (hub, what) = self.hubs.holding(tile).zip(what_of(fixture).filter(first)).ok_or(Refusal::NoPlace)?;
                // A hub's one post is a player's to raise, and its tents until a planner has them
                let mine = match what {
                    What::Post => self.hubs.standing(hub, What::Post).next().is_none(),
                    What::Home => !self.hubs.hired(hub).any(|zone| zone == Zone::Residential),
                    _ => false,
                };
                let plan = self.hubs.raised_at(hub, what, tile).filter(|_| mine).ok_or(Refusal::NoPlace)?;
                let mut raised = fixture.begun(cover).ok_or(Refusal::NoRoom)?;
                while let Some(next) = building::advanced(raised) {
                    raised = next;
                }
                if fixture.needs().taken(&bag.stock).is_none() {
                    return Err(Refusal::NoMaterials);
                }
                if occupied(&self.nntree, tile, z) {
                    return Err(Refusal::Occupied);
                }
                // It is turned to open where the hub's plan has its front
                let turn = plan.leaves_on(tile).and_then(|item| fixture.lies(&item.tiles, item.front)).map_or(0, |(_, turn)| turn);
                Ok(building::turning(raised, turn))
            }
            Job::Build(construct) => {
                let raised = construct.raised(cover).ok_or(Refusal::NoRoom)?;
                let cost = construct.cost();
                if bag.count(cost.kind) < cost.count {
                    return Err(Refusal::NoMaterials);
                }
                if occupied(&self.nntree, tile, z) {
                    return Err(Refusal::Occupied);
                }
                if construct.kind == Kind::Hearth {
                    if !self.hubs.founds(tile) {
                        return Err(Refusal::Held);
                    }
                    if self.dens.stands_within(Qrz { q: tile.0, r: tile.1, z }, CAMP_REACH) {
                        return Err(Refusal::Den);
                    }
                }
                Ok(raised)
            }
            Job::TakeDown => {
                let (razed, _) = building::razed(cover).ok_or(Refusal::Nothing)?;
                match self.constructs.on(tile) {
                    Some(built) if built.by != Owner::Player(who) => Err(Refusal::NotYours),
                    _ => Ok(razed),
                }
            }
        }
    }
}

/// Answers each build a player asks for: a construct on the tile it
/// faces, what stands there taken down, or a fixture raised for a hub on
/// the tile named. Where the tile and the bag allow it, and the player is
/// on its feet, not swimming and not gliding, what is to be built is placed
/// ([`work_on_placed`]), and it is set to work on what is to come down.
pub fn try_build(
    mut reader: MessageReader<Try>,
    settings: Res<common_bevy::settings::Settings>,
    mut site: Site,
    time: Res<Time>,
    mut players: Query<(&Loc, &Heading, &Position, &mut Inventory, &Character, &mut Hands, Option<&common_bevy::components::entity_type::EntityType>, Option<&common_bevy::components::status::Status>, &common_bevy::components::AirTime)>,
) {
    for message in reader.read() {
        let (ent, job, named) = match message {
            Try { event: Event::Build { ent, construct } } => (*ent, construct.map_or(Job::TakeDown, Job::Build), None),
            Try { event: Event::Raise { ent, fixture, q, r } } => (*ent, Job::Raise(*fixture), Some((*q, *r))),
            _ => continue,
        };
        let Ok((loc, heading, position, mut held, &Character(who), mut hands, typ, status, air)) = players.get_mut(ent) else {
            warn!("build: {ent} is not a player");
            continue;
        };
        let draft = common_bevy::components::entity_type::actor::ActorIdentity::draft_of(typ, status);
        if hands.work.is_some() || air.state == common_bevy::components::Air::Gliding || common_bevy::systems::movement::swimming(*position, draft, site.ground.map()) {
            continue;
        }
        // A fixture goes on the nearest tile its hub takes it on, as the ground lies now
        if let Some(id) = named.and_then(|tile| site.raised_for(**loc, tile)) {
            survey(&mut site, id, 0);
        }
        let (q, r) = match (job, named) {
            (Job::Raise(fixture), Some(tile)) => site.snapped(**loc, tile, fixture).unwrap_or(tile),
            _ => faced(**loc, *heading),
        };
        site.told((q, r), job);
        // Provided, the bag is given what the job takes and it lacks, once the job is one it may do
        let given = if crate::systems::settlers::provided(&settings) { lacking(&held, job) } else { Vec::new() };
        let mut with = held.clone();
        given.iter().for_each(|stack| with.add(*stack));
        let bag = &with;
        let (cover, stands) = match site.planned(who, **loc, (q, r), job, bag) {
            Ok(stands) => {
                for stack in &given {
                    held.add(*stack);
                    site.moved.write(Moved::stack(*stack, Holder::World, Holder::Character(who), Cause::Grant));
                }
                if !given.is_empty() {
                    site.writer.write(Do { event: Event::Inventory { ent, bag: held.clone() } });
                }
                (site.ground.cover(q, r).unwrap_or_default(), stands)
            }
            Err(why) => {
                info!("build: {ent} at {:?} cannot {job:?} on ({q}, {r}): {why:?}", **loc);
                continue;
            }
        };
        let of = |what: Raised| building::Site { at: (q, r), turn: building::turn(stands), what };
        let task = Task::Build { q, r, job };
        match (job, building::standing(cover)) {
            (Job::Build(construct), _) => hands.place(task, of(Raised::Construct(construct))),
            (Job::Raise(fixture), _) => hands.place(task, of(Raised::Fixture(fixture))),
            (Job::TakeDown, Some(construct)) => {
                let now = Moment::ZERO + time.elapsed();
                let until = now + settings.lasts(common_bevy::settings::Setting::WorkTime);
                hands.take_up(Working { task, shows: Activity::Raze(of(Raised::Construct(construct))), until }, *position, *heading, now);
            }
            (Job::TakeDown, None) => {}
        }
    }
}

/// Sets each player that stands still by what it placed to work on it, turned to
/// it, on its feet and at nothing else; and lets go of what one has gone far
/// from. A thing on a tile of its own is worked on from beside that tile, and a
/// piece of a bridge from beside it (`Bridge::beside`). Work broken off, as the
/// player steps away, begins anew once it is back.
#[allow(clippy::type_complexity)]
pub fn work_on_placed(
    settings: Res<common_bevy::settings::Settings>,
    bridges: Res<crate::systems::bridges::Bridges>,
    map: Res<common_bevy::resources::map::Map>,
    time: Res<Time>,
    mut players: Query<(&Loc, &mut Heading, &mut common_bevy::components::Turn, &Position, &mut Hands, Option<&common_bevy::components::entity_type::EntityType>, Option<&common_bevy::components::status::Status>, &common_bevy::components::AirTime)>,
) {
    let now = Moment::ZERO + time.elapsed();
    for (loc, mut heading, mut turn, position, mut hands, typ, status, air) in &mut players {
        let Some(placed) = hands.placed else { continue };
        // Its middle in the frame of the player's tile, and whether the player is beside it
        let (middle, near) = match placed.task {
            Task::Build { q, r, .. } => {
                let middle = common_bevy::geometry::flat_top_tile_center(q - position.tile.q, r - position.tile.r, 1.0);
                (Some(Vec2::from(middle)), qrz::hex_distance((loc.q, loc.r), (q, r)) == 1)
            }
            Task::Bridge { of, piece } => bridges.beside(&map, of, piece, **loc, position).map_or((None, false), |(middle, near)| (Some(middle), near)),
            Task::Gather { .. } => (None, false),
        };
        let off = middle.map_or(f32::INFINITY, |middle| middle.distance(position.offset.xz()) / 3f32.sqrt());
        if off > PLACED_REACH {
            hands.placed = None;
            continue;
        }
        let since = placed.still.filter(|(at, _)| at == position).map_or(now, |(_, since)| since);
        if placed.still != Some((*position, since)) {
            hands.placed = Some(crate::systems::gathering::Placed { still: Some((*position, since)), ..placed });
        }
        let draft = common_bevy::components::entity_type::actor::ActorIdentity::draft_of(typ, status);
        let busy = hands.work.is_some() || hands.looting() || !air.state.grounded() || common_bevy::systems::movement::swimming(*position, draft, &map);
        if !near || busy || now.since(since) < STILL {
            continue;
        }
        let facing = middle.and_then(|middle| Heading::facing(position.offset.xz(), middle)).unwrap_or(*heading);
        if *heading != facing {
            (*heading, turn.heading) = (facing, facing);
        }
        let until = now + settings.lasts(common_bevy::settings::Setting::WorkTime);
        hands.take_up(Working { task: placed.task, shows: Activity::Raise(placed.site), until }, *position, facing, now);
    }
}

/// Ends each player's work on a construct as its time is up: done, if the
/// tile and the bag still allow it. Building spends the materials and stands the
/// construct, a hearth as a home in a hub; taking down lays the materials
/// as a pile, and a hearth's players are at home at the haven.
#[allow(clippy::too_many_arguments)]
pub fn finish_building(
    mut site: Site,
    mut camps: ResMut<Camps>,
    mut depots: ResMut<Depots>,
    settling: Res<Settling>,
    time: Res<Time>,
    runtime: Res<combat::RunTime>,
    mut commands: Commands,
    mut players: Query<(Entity, &Loc, &Heading, &mut Inventory, &Character, &mut Hands)>,
    homes: Query<(Entity, &Character, Option<&Home>, Option<&Lives>)>,
) {
    let now = Moment::ZERO + time.elapsed();
    for (ent, loc, heading, mut bag, &Character(who), mut hands) in &mut players {
        let Some(Working { task: Task::Build { q, r, job }, .. }) = hands.work.filter(|work| now >= work.until) else { continue };
        hands.work = None;
        if job != Job::TakeDown {
            hands.placed = None;
        }
        let tile = (q, r);
        if let (Job::Raise(_), Some(id)) = (job, site.hubs.holding(tile)) {
            survey(&mut site, id, 0);
        }
        site.told(tile, job);
        let cover = match site.planned(who, **loc, tile, job, &bag) {
            Ok(cover) if matches!(job, Job::Raise(_)) || faced(**loc, *heading) == tile => cover,
            refused => {
                info!("build: {ent} finished {:?} on {tile:?}, which it can no longer do: {refused:?}", job);
                continue;
            }
        };
        match job {
            Job::Build(construct) => {
                let cost = construct.cost();
                bag.remove(cost.kind, cost.count);
                site.moved.write(Moved::stack(cost, Holder::Character(who), Holder::World, Cause::Build));
                site.writer.write(Do { event: Event::Inventory { ent, bag: bag.clone() } });
                site.constructs.raise(tile, Built { by: Owner::Player(who) });
                site.ground.set(&mut site.writer, tile.0, tile.1, cover);
                info!("build: {ent} built a {} on {tile:?}", construct.name());
                if construct.kind == Kind::Hearth {
                    let hub = site.hubs.founded(tile);
                    camps.found(tile, runtime.when(&time) + settling.arrives);
                    info!("build: the hearth on {tile:?} founds {hub:?}");
                    // Its builder returns there from then
                    if let Some((z, _)) = site.ground.lies(tile.0, tile.1) {
                        let home = Qrz { q: tile.0, r: tile.1, z: z + 1 };
                        commands.entity(ent).insert(Home(home));
                        site.writer.write(Do { event: Event::Home { ent, home: Some(home) } });
                    }
                }
                report(&site.hubs);
            }
            Job::Raise(fixture) => {
                let plan = site.hubs.holding(tile).zip(what_of(fixture)).and_then(|(hub, what)| Some((hub, what, site.hubs.raised_at(hub, what, tile)?)));
                let camp = plan.as_ref().filter(|(.., plan)| parked(&camps, plan)).and_then(|&(hub, ..)| camp_of(&site.hubs, &camps, hub));
                let Some((((hub, what, plan), camp), spent)) = plan.zip(camp).zip(fixture.needs().taken(&bag.stock)) else { continue };
                for stack in spent {
                    bag.remove(stack.kind, stack.count);
                    site.moved.write(Moved::stack(stack, Holder::Character(who), Holder::World, Cause::Build));
                }
                site.writer.write(Do { event: Event::Inventory { ent, bag: bag.clone() } });
                carry(&mut site, &mut camps, &mut depots, camp, &plan, runtime.when(&time), &homes, &mut commands);
                site.constructs.raise(tile, Built { by: Owner::Camp(hub.0, hub.1) });
                site.ground.set(&mut site.writer, tile.0, tile.1, cover);
                info!("build: {ent} raised a {} on {tile:?} for {hub:?}", fixture.name());
                if what == What::Post {
                    camps.posted(camp, runtime.when(&time) + settling.arrives);
                    info!("build: {hub:?} has a hitching post, and a settler is on its way");
                }
                report(&site.hubs);
            }
            Job::TakeDown => {
                let Some(ground) = site.ground.open(tile.0, tile.1) else { continue };
                let Some((_, stack)) = site.ground.on(ground).and_then(building::razed) else { continue };
                // A hub goes with the hearth its founder takes down, and
                // its camp: what it held lies about its hearth's tile, and
                // what it raised stands until a hub comes to hold the ground
                let hub = site.hubs.of_hearth(tile).filter(|&id| site.hubs.hearth(id) == Some(tile));
                site.constructs.fell(tile);
                if let Some(id) = hub {
                    site.hubs.razed(id);
                    let (camp, settlers) = camps.gone((id.0, id.1));
                    let camp = camp.map_or(Vec::new(), |camp| camp.holds()).into_iter().map(|stack| (stack.into(), Holder::Camp(id.0, id.1)));
                    let depot = totals(&depots.gone((id.0, id.1))).into_iter().map(|stack| (stack.into(), Holder::Depot(id.0, id.1)));
                    site.spilled.write(Spilled { at: ground + Qrz::Z, held: camp.chain(depot).collect(), cause: Cause::TakeDown });
                    for settler in settlers {
                        commands.write_message(Do { event: Event::Despawn { ent: settler, died: false } });
                    }
                }
                site.piles.lay((ground, building::SLOT), stack, site.clock.when());
                site.moved.write(Moved::stack(stack, Holder::World, Holder::Pile(ground, building::SLOT), Cause::TakeDown));
                site.ground.set_on(&mut site.writer, ground, cover);
                rehouse(&site, &homes, &mut commands);
                info!("build: {ent} took down what stood on {tile:?}");
                report(&site.hubs);
            }
        }
    }
}

/// Says how every hub stands.
fn report(hubs: &Hubs) {
    for (id, hearth, size) in hubs.each() {
        info!("hubs: {id:?} has its hearth on {hearth:?}, planned for {}, {} things, a wall of {}, {size} players and {} settlers who defend {}", hubs.wants(id), hubs.items(id).len(), hubs.ground(id).map_or(0, |ground| ground.wall.len()), hubs.settlers(id), hubs.held(id));
    }
}

/// What `job` takes that `bag` does not hold, as stacks.
fn lacking(bag: &Inventory, job: Job) -> Vec<common::Stack> {
    match job {
        Job::Build(construct) => {
            let cost = construct.cost();
            let short = cost.count.saturating_sub(bag.count(cost.kind));
            (short > 0).then_some(common::Stack { kind: cost.kind, count: short }).into_iter().collect()
        }
        Job::Raise(fixture) => crate::systems::settlers::stacks(fixture.needs().less(&bag.stock)).collect(),
        Job::TakeDown => Vec::new(),
    }
}

/// Answers each player asking where a fixture it would raise by hand
/// would stand: the tile [`try_build`] would stand it on and the way it
/// would be turned there, where it would raise it at all.
pub fn try_site(mut reader: MessageReader<Try>, settings: Res<common_bevy::settings::Settings>, mut site: Site, mut commands: Commands, players: Query<(&Loc, &Inventory, &Character)>) {
    for message in reader.read() {
        let Try { event: Event::Sited { ent, fixture, q, r, .. } } = message else { continue };
        let (ent, fixture, named) = (*ent, *fixture, (*q, *r));
        let Ok((loc, bag, &Character(who))) = players.get(ent) else { continue };
        // Where it would stand is found on the ground as it lies now
        if let Some(id) = site.raised_for(**loc, named) {
            survey(&mut site, id, 0);
        }
        let mut with = bag.clone();
        if crate::systems::settlers::provided(&settings) {
            lacking(bag, Job::Raise(fixture)).into_iter().for_each(|stack| with.add(stack));
        }
        let stands = site.snapped(**loc, named, fixture).and_then(|at| Some((at, site.planned(who, **loc, at, Job::Raise(fixture), &with).ok()?)));
        let ((q, r), turn) = stands.map_or((named, None), |(at, cover)| (at, Some(building::turn(cover))));
        commands.write_message(Do { event: Event::Sited { ent, fixture, q, r, turn } });
    }
}

/// Holds where each player returns and where it lives to what the hubs
/// say, and tells its client what changed: it returns to its hub's hearth
/// where the one it claimed is one no more, and to the haven where no hub
/// holds that ground; it lives where its home was moved to, and in no home
/// where its own stands no more.
pub fn rehouse(site: &Site, homes: &Query<(Entity, &Character, Option<&Home>, Option<&Lives>)>, commands: &mut Commands) {
    for (ent, &Character(who), home, lives) in homes.iter() {
        if let Some(home) = home {
            let now = site.hubs.returns((home.0.q, home.0.r));
            if now != Some((home.0.q, home.0.r)) {
                let home = now.map(|tile| stood(&site.islands, tile));
                match home {
                    Some(home) => commands.entity(ent).insert(Home(home)),
                    None => commands.entity(ent).remove::<Home>(),
                };
                commands.write_message(Do { event: Event::Home { ent, home } });
            }
        }
        if let Some(lives) = lives {
            let now = site.hubs.home_of(who);
            if now != Some((lives.0.q, lives.0.r)) {
                let home = now.map(|tile| stood(&site.islands, tile));
                match home {
                    Some(home) => commands.entity(ent).insert(Lives(home)),
                    None => commands.entity(ent).remove::<Lives>(),
                };
                commands.write_message(Do { event: Event::Lives { ent, home } });
            }
        }
    }
}

/// Answers each G a player presses on a hearth or a tent in its reach. A
/// hub's hearth is where the player returns from then, whoever it is. A
/// tent that is a home of a hub with room for the player is its home: the
/// player lives in the hub, and the hearth its founder laid is the hub's
/// from then.
pub fn try_use(mut reader: MessageReader<Try>, mut site: Site, mut commands: Commands, time: Res<Time>, runtime: Res<combat::RunTime>, players: Query<(&Loc, &Heading, &Character)>) {
    for message in reader.read() {
        let Try { event: Event::Gather { ent, q, r, slot } } = message else { continue };
        let (ent, q, r, slot) = (*ent, *q, *r, *slot as usize);
        let Ok((loc, heading, &Character(who))) = players.get(ent) else { continue };
        if !crate::systems::gathering::in_reach(**loc, *heading, q, r) {
            continue;
        }
        // Any tile of a home on more than one claims the home, where it stands
        let (q, r) = building::holder(|tile| site.ground.cover(tile.0, tile.1).unwrap_or_default(), (q, r));
        let Some((z, cover)) = site.ground.lies(q, r) else { continue };
        if slot >= common::TILE_SLOTS as usize || !building::used(cover, slot) {
            continue;
        }
        let tile = (q, r);
        let home = Qrz { q, r, z: z + 1 };
        if site.hubs.hearthed(tile) {
            commands.entity(ent).insert(Home(home));
            site.writer.write(Do { event: Event::Home { ent, home: Some(home) } });
            info!("build: {ent} returns to the hearth on {tile:?} from now");
            continue;
        }
        // Refused, the player lives where it did
        let Some(hub) = site.hubs.holding(tile).filter(|_| site.hubs.claim(who, tile, runtime.when(&time))) else {
            info!("build: {ent} cannot make its home on {tile:?}, which has no room or is no hub's");
            continue;
        };
        commands.entity(ent).insert(Lives(home));
        if let Some(hearth) = site.hubs.hearth(hub).filter(|_| building::fixture(cover).is_some()) {
            site.constructs.raise(hearth, Built { by: Owner::Camp(hub.0, hub.1) });
            if let Some(ground) = site.ground.open(hearth.0, hearth.1) {
                site.ground.altered(ground);
            }
        }
        site.writer.write(Do { event: Event::Lives { ent, home: Some(home) } });
        info!("build: {ent} lives on {tile:?}, of {hub:?}");
        report(&site.hubs);
    }
}

/// A player standing on ground a hub holds.
#[derive(Component)]
pub struct Sheltered;

/// Tells each player's client whether it stands on ground a hub holds, as
/// it enters the world and whenever that changes.
pub fn shelter(mut commands: Commands, hubs: Res<Hubs>, mut writer: MessageWriter<Do>, players: Query<(Entity, &Loc, Ref<Character>, Has<Sheltered>)>) {
    for (ent, loc, character, was) in &players {
        let held = hubs.holding((loc.q, loc.r)).is_some();
        if held == was && !character.is_added() {
            continue;
        }
        if held {
            commands.entity(ent).insert(Sheltered);
        } else {
            commands.entity(ent).remove::<Sheltered>();
        }
        writer.write(Do { event: Event::Sheltered { ent, held } });
    }
}

/// Counts each character that enters the world among the players of late,
/// living in the home it left by, or where that was moved to, while one
/// stands for it, and returning to the hearth it left by, or to the one
/// its ground's hub has now (`Hubs::returns`). Tells its client both.
pub fn house(
    mut commands: Commands,
    mut hubs: ResMut<Hubs>,
    mut writer: MessageWriter<Do>,
    islands: Res<Islands>,
    runtime: Res<combat::RunTime>,
    time: Res<Time>,
    entered: Query<(Entity, &Character, Option<&Home>, Option<&Lives>), Added<Character>>,
) {
    for (ent, &Character(who), home, lives) in &entered {
        hubs.entered(who, lives.map(|lives| (lives.0.q, lives.0.r)), runtime.when(&time));
        let lives = hubs.home_of(who).map(|tile| stood(&islands, tile));
        let home = home.and_then(|home| hubs.returns((home.0.q, home.0.r))).map(|tile| stood(&islands, tile));
        match lives {
            Some(lives) => commands.entity(ent).insert(Lives(lives)),
            None => commands.entity(ent).remove::<Lives>(),
        };
        match home {
            Some(home) => commands.entity(ent).insert(Home(home)),
            None => commands.entity(ent).remove::<Home>(),
        };
        writer.write(Do { event: Event::Home { ent, home } });
        writer.write(Do { event: Event::Lives { ent, home: lives } });
    }
}
