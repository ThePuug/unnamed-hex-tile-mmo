//! Bridges: a player at a landing of a crossing raises the tower of its bridge there, and once one
//! stands on either shore and its cables hang between them, lays its deck a span at a time from
//! either end. Each piece is spent on from its bag, and the deck of a span is ground from
//! then. Where a bridge may stand, how it runs and what its deck goes over are the world's
//! (`world::bridge`), and what is built next the bridge's ([`Bridge::next`]); what stands is
//! kept with the rest of what players changed ([`WorldChanges`]). Nothing is built on a deck and
//! no one takes a piece down.
//!
//! What a bridge goes over is read from its two islands' ground, off the main thread: of each
//! crossing near a player, and of each bridge begun within the far ground's reach of one, which
//! is told to clients from there as dens and hubs are ([`Places`]).

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use bevy::tasks::{block_on, futures_lite::future::poll_once, AsyncComputeTaskPool, Task};
use common::building::{Raised, Site};
use common_bevy::{
    bridge::{Bridge, Built, Piece},
    components::{entity_type::{actor::ActorIdentity, EntityType}, equipment::Inventory, heading::Heading, position::Position, status::Status, Air, AirTime, Loc},
    message::{Do, Event, Try},
    moment::Moment,
    place::Place,
    plugins::nntree::NNTree,
    relief::reach_tiles,
    resources::map::Map,
    settings::Settings,
};
use qrz::{Convert, Qrz};

use crate::{
    resources::{islands::Islands, Lobby},
    systems::{
        building::occupied,
        characters::Character,
        economy::{Cause, Holder, Moved},
        gathering::{Ground, Hands, Joins, Task as Doing, WorldChanges, Working},
        places::Places,
        settlers::{provided, stacks},
    },
};

/// How far from a player a crossing with nothing built is told of, in tiles: well before it could
/// build there, and no further than the ground the server holds about it.
const NEAR: i32 = 90;

/// A bridge whose ground is read: the tile it is told about, itself with none of it built, and
/// each tile of its deck with its span.
#[derive(Clone)]
struct Known {
    at: Qrz,
    bridge: Bridge,
    decks: Vec<(Qrz, i8, u8)>,
}

impl Known {
    fn read(islands: &Islands, crossing: &world::bridge::Crossing) -> Known {
        let decks: Vec<_> = crossing.tiles().into_iter().filter_map(|((q, r), _)| Some(((q, r), islands.deck_at(q, r)?))).collect();
        Known {
            at: Bridge::at(crossing),
            bridge: Bridge::over(crossing, &decks),
            decks: decks.into_iter().map(|((q, r), deck)| (Qrz { q, r, z: deck.ground.z }, deck.ground.fine, deck.span)).collect(),
        }
    }

    /// The bridge as far as it is `built`.
    fn built(&self, built: Built) -> Bridge {
        Bridge { built, ..self.bridge.clone() }
    }
}

/// Every bridge whose ground is read, and those being read.
#[derive(Resource, Default)]
pub struct Bridges {
    known: HashMap<Joins, Known>,
    reading: Option<Task<Vec<(Joins, Known)>>>,
}

impl Bridges {
    /// What a player at `position`, on `loc` and facing `heading`, builds next, and of which
    /// bridge: none where it stands at the end of none, or on another level.
    fn next(&self, map: &Map, built: impl Fn(Joins) -> Built, loc: Qrz, position: &Position, heading: Heading) -> Option<(Joins, Piece)> {
        let floor = map.stood(loc)?;
        self.known.iter().filter(|(_, known)| common::grid::walked(floor.z, known.at.z)).find_map(|(&of, known)| {
            let from: Vec3 = map.convert(Qrz { z: 0, ..position.tile - known.at });
            Some((of, known.built(built(of)).next((from + position.offset).xz(), heading.to_world_dir())?))
        })
    }
}

impl Bridges {
    /// Where the middle of `piece` of the bridge that joins `of` lies, in the frame of the tile of
    /// `position`, and whether a player there, on `loc`, is beside it and on its level: none where
    /// the bridge is not known.
    pub fn beside(&self, map: &Map, of: Joins, piece: Piece, loc: Qrz, position: &Position) -> Option<(Vec2, bool)> {
        let known = self.known.get(&of)?;
        let tile: Vec3 = map.convert(Qrz { z: 0, ..position.tile - known.at });
        let (middle, near) = known.bridge.beside(piece, (tile + position.offset).xz());
        let level = map.stood(loc).is_some_and(|floor| common::grid::walked(floor.z, known.at.z));
        Some((middle - tile.xz(), near && level))
    }
}

/// How far a tile lies from the nearest place of a crossing's line, in tiles.
fn off(crossing: &world::bridge::Crossing, at: Qrz) -> f64 {
    let (along, aside) = crossing.along(world::hex_to_world(at.q, at.r));
    let past = (along - crossing.long()).max(-along).max(0.0);
    (past * past + aside * aside).sqrt()
}

/// Reads the ground of the crossings near each player and of the bridges begun within reach of
/// one, and has each stand among the [`Places`] as far as it is built, its towers on the map.
pub fn stand_bridges(mut bridges: ResMut<Bridges>, changes: Res<WorldChanges>, islands: Res<Islands>, map: Res<Map>, lobby: Res<Lobby>, players: Query<&Loc>, mut places: ResMut<Places>) {
    let bridges = &mut *bridges;
    if let Some(read) = bridges.reading.as_mut().and_then(|task| block_on(poll_once(task))) {
        bridges.reading = None;
        bridges.known.extend(read);
    }
    let at: Vec<Qrz> = lobby.right_values().filter_map(|&player| players.get(player).ok()).map(|loc| **loc).collect();
    if bridges.reading.is_none() && !at.is_empty() {
        let (islands, known, begun) = (islands.clone(), bridges.known.keys().copied().collect::<HashSet<Joins>>(), changes.bridges().collect::<Vec<Joins>>());
        let at = at.clone();
        bridges.reading = Some(AsyncComputeTaskPool::get().spawn(async move {
            let within = |crossing: &world::bridge::Crossing, reach: i32| at.iter().any(|&at| off(crossing, at) <= f64::from(reach));
            let mut wanted: HashMap<Joins, world::bridge::Crossing> = HashMap::new();
            for crossing in at.iter().flat_map(|at| islands.crossings(at.q, at.r)).filter(|crossing| !known.contains(&crossing.of) && within(crossing, NEAR)) {
                wanted.insert(crossing.of, crossing);
            }
            for of in begun.into_iter().filter(|of| !known.contains(of)) {
                if let Some(crossing) = islands.crossing(of).filter(|crossing| within(crossing, reach_tiles())) {
                    wanted.insert(of, crossing);
                }
            }
            wanted.into_iter().map(|(of, crossing)| (of, Known::read(&islands, &crossing))).collect()
        }));
    }
    let mut stand = HashSet::new();
    for (&of, known) in &bridges.known {
        let bridge = known.built(changes.built(of));
        let near = at.iter().any(|at| at.flat_distance(&known.at) <= NEAR + world_long(&bridge));
        if bridge.built.begun() || near {
            stand.insert(known.at);
            let place = Place::Bridge(bridge);
            if places.on(known.at) != Some(&place) {
                map.set_solids((known.at.q, known.at.r), &known.built(changes.built(of)).legs());
                places.put(known.at, place);
            }
        }
    }
    places.keep(|at, place| !matches!(place, Place::Bridge(_)) || stand.contains(at));
}

/// How long a bridge is, in tiles.
fn world_long(bridge: &Bridge) -> i32 {
    (bridge.runs().0 / 3f32.sqrt()).ceil() as i32
}

/// Places the next piece of a bridge for each player that asks to build one, where it stands at the
/// end of one and its bag pays for that, on its feet and not swimming or gliding: it is worked on
/// from beside it (`building::work_on_placed`).
#[allow(clippy::type_complexity)]
pub fn try_bridge(
    mut reader: MessageReader<Try>,
    settings: Res<Settings>,
    bridges: Res<Bridges>,
    ground: Ground,
    mut writer: MessageWriter<Do>,
    mut moved: MessageWriter<Moved>,
    mut players: Query<(&Loc, &Heading, &Position, &mut Inventory, &Character, &mut Hands, Option<&EntityType>, Option<&Status>, &AirTime)>,
) {
    for message in reader.read() {
        let Try { event: Event::Bridge { ent } } = message else { continue };
        let ent = *ent;
        let Ok((loc, heading, position, mut bag, &Character(who), mut hands, typ, status, air)) = players.get_mut(ent) else {
            warn!("bridge: {ent} is not a player");
            continue;
        };
        let swims = common_bevy::systems::movement::swimming(*position, ActorIdentity::draft_of(typ, status), ground.map());
        if hands.work.is_some() || air.state == Air::Gliding || swims {
            continue;
        }
        let Some((of, piece)) = bridges.next(ground.map(), |of| ground.built(of), **loc, position, *heading) else {
            info!("bridge: {ent} at {:?} faces nothing to build", **loc);
            continue;
        };
        if provided(&settings) {
            let given: Vec<_> = stacks(piece.needs().less(&bag.stock)).collect();
            for stack in &given {
                bag.add(*stack);
                moved.write(Moved::stack(*stack, Holder::World, Holder::Character(who), Cause::Grant));
            }
            if !given.is_empty() {
                writer.write(Do { event: Event::Inventory { ent, bag: bag.clone() } });
            }
        }
        if piece.needs().taken(&bag.stock).is_none() {
            info!("bridge: {ent} has not what {piece:?} takes");
            continue;
        }
        let at = bridges.known[&of].at;
        hands.place(Doing::Bridge { of, piece }, Site { at: (at.q, at.r), turn: 0, what: Raised::Piece(piece) });
    }
}

/// Builds each piece whose player's work is up, where it is still to be had and the bag still pays
/// for it. A span that stands on ground close under it is not laid while anyone is there.
pub fn finish_bridge(
    bridges: Res<Bridges>,
    mut ground: Ground,
    nntree: Res<NNTree>,
    time: Res<Time>,
    mut writer: MessageWriter<Do>,
    mut moved: MessageWriter<Moved>,
    mut places: ResMut<Places>,
    mut players: Query<(Entity, &Loc, &Position, &mut Inventory, &Character, &mut Hands)>,
) {
    let now = Moment::ZERO + time.elapsed();
    for (ent, loc, position, mut bag, &Character(who), mut hands) in &mut players {
        let Some(Working { task: Doing::Bridge { of, piece }, .. }) = hands.work.filter(|work| now >= work.until) else { continue };
        (hands.work, hands.placed) = (None, None);
        let beside = bridges.beside(ground.map(), of, piece, **loc, position).is_some_and(|(_, near)| near);
        let Some((known, spent)) = bridges.known.get(&of).filter(|known| beside && known.built(ground.built(of)).takes(piece)).zip(piece.needs().taken(&bag.stock)) else {
            info!("bridge: {ent} finished {piece:?} of {of:?}, which it can no longer build");
            continue;
        };
        let within = |&(q, r, on): &(i16, i16, u8)| piece == Piece::Span(on) && ground.map().get_by_qr(known.at.q + i32::from(q), known.at.r + i32::from(r)).is_some_and(|(floor, _)| occupied(&nntree, (floor.q, floor.r), floor.z));
        if known.bridge.cribs.iter().any(within) {
            info!("bridge: {piece:?} of {of:?} would stand on someone");
            continue;
        }
        for stack in spent {
            bag.remove(stack.kind, stack.count);
            moved.write(Moved::stack(stack, Holder::Character(who), Holder::World, Cause::Build));
        }
        writer.write(Do { event: Event::Inventory { ent, bag: bag.clone() } });
        let decks: Vec<(Qrz, i8)> = known.decks.iter().filter(|(.., on)| piece == Piece::Span(*on)).map(|&(tile, fine, _)| (tile, fine)).collect();
        ground.bridge(&mut writer, of, piece, decks);
        // Seen as it stands at once, not as the places are next gone over
        let bridge = known.built(ground.built(of));
        ground.map().set_solids((known.at.q, known.at.r), &bridge.legs());
        places.put(known.at, Place::Bridge(bridge));
        info!("bridge: {ent} built {piece:?} of the bridge between {:?} and {:?}{}", of[0], of[1], if known.built(ground.built(of)).whole() { ", which is whole" } else { "" });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systems::{actor::{generate_chunk, merge_and_pack, VisibleChunkCache}, gathering::TileChanged};
    use bevy::ecs::system::RunSystemOnce;
    use common::{building::{SPAN, TOWER}, gathering::{Material, Stack, Stackable}, network::Identity};
    use common_bevy::chunk::{loc_to_chunk, ChunkId};
    use std::time::Duration;

    const WOOD: Stackable = Stackable::Material(Material::Softwood);
    const STONE: Stackable = Stackable::Material(Material::Sandstone);

    /// A crossing of the world with the ground about it on the map, and a player with `wood` and
    /// stone enough for two towers who holds every chunk of it.
    fn beside_a_crossing(wood: u32) -> (App, Entity, world::bridge::Crossing) {
        let islands = Islands::new(world::WORLD_SEED, default(), default());
        let crossing = islands.crossings(0, 0)[0];
        let known = Known::read(&islands, &crossing);
        let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
        let changes = WorldChanges::default();
        let chunks: HashSet<ChunkId> = crossing.tiles().into_iter().flat_map(|((q, r), _)| Qrz { q, r, z: 0 }.ring(6)).map(loc_to_chunk).collect();
        for &chunk in &chunks {
            merge_and_pack(&generate_chunk(chunk, &islands), &map, &changes);
        }
        let mut app = App::new();
        app.add_message::<Try>().add_message::<Do>().add_message::<Moved>().add_message::<TileChanged>();
        app.insert_resource(Time::<()>::default()).insert_resource(islands).insert_resource(map).insert_resource(changes);
        app.init_resource::<Settings>().init_resource::<NNTree>().init_resource::<Places>();
        app.insert_resource(Bridges { known: HashMap::from([(crossing.of, known)]), reading: None });
        let bag = Inventory { stock: vec![Stack { kind: WOOD, count: wood }, Stack { kind: STONE, count: 2 * TOWER.stone }], ..default() };
        let mut cache = VisibleChunkCache::default();
        cache.sent.extend(chunks);
        let player = app.world_mut().spawn((Loc::default(), common_bevy::components::Turn::default(), Heading::NORTH, Position::default(), bag, Character(Identity::Key([7; 16])), Hands::default(), AirTime::default(), cache)).id();
        (app, player, crossing)
    }

    /// Stands the player `on` tiles along the bridge from its first end, facing its other, or back.
    fn stand(app: &mut App, player: Entity, crossing: &world::bridge::Crossing, on: f64, ahead: bool) {
        let share = on / crossing.long();
        let [a, b] = crossing.ends;
        let (q, r) = world::world_to_hex(a.0 + (b.0 - a.0) * share, a.1 + (b.1 - a.1) * share);
        let floor = app.world().resource::<Map>().stood(Qrz { q, r, z: crossing.ground().z + 1 }).expect("the ground is held");
        let way = Bridge::over(crossing, &[]).runs().1;
        let heading = Heading::from_world_dir(if ahead { way } else { -way }).unwrap();
        app.world_mut().entity_mut(player).insert((Loc::new(floor + Qrz::Z), Position::at_tile(floor + Qrz::Z), heading));
    }

    /// Asks to build what is next and works until it would stand.
    fn build(app: &mut App, player: Entity) {
        app.world_mut().write_message(Try { event: Event::Bridge { ent: player } });
        app.world_mut().run_system_once(try_bridge).unwrap();
        app.world_mut().resource_mut::<Messages<Try>>().clear();
        work(app, 60_000);
    }

    /// Lets the player work on what it placed for so long, standing where it stands.
    fn work(app: &mut App, ms: u64) {
        for ms in [0, 200, ms] {
            app.world_mut().resource_mut::<Time>().advance_by(Duration::from_millis(ms));
            app.world_mut().run_system_once(crate::systems::building::work_on_placed).unwrap();
        }
        app.world_mut().run_system_once(finish_bridge).unwrap();
    }

    /// Raises both towers, each from its own shore.
    fn hang(app: &mut App, player: Entity, crossing: &world::bridge::Crossing) {
        for (on, ahead) in [(0.0, true), (crossing.long(), false)] {
            stand(app, player, crossing, on, ahead);
            build(app, player);
        }
        assert!(app.world().resource::<WorldChanges>().built(crossing.of).hung());
    }

    fn wood(app: &App, player: Entity) -> u32 {
        app.world().get::<Inventory>(player).unwrap().count(WOOD)
    }

    /// A bridge is built by hand from both shores, its towers and then its deck, a load to a piece,
    /// until it is whole and takes no more; every client holding its ground hears of each tile, and a chunk built since
    /// has the deck in it.
    #[test]
    fn a_bridge_is_built_from_both_shores() {
        let (mut app, player, crossing) = beside_a_crossing(400);
        stand(&mut app, player, &crossing, 0.0, true);
        build(&mut app, player);
        build(&mut app, player);
        assert_eq!(app.world().resource::<WorldChanges>().built(crossing.of), Built { towers: 0b01, spans: 0 }, "no span is laid from one tower");
        hang(&mut app, player, &crossing);
        assert_eq!((wood(&app, player), app.world().get::<Inventory>(player).unwrap().count(STONE)), (400 - 2 * TOWER.wood, 0));
        let known = app.world().resource::<Bridges>().known[&crossing.of].clone();
        let (spans, long) = (known.bridge.over.count_ones(), crossing.long() / f64::from(crossing.spans()));
        let laid = |app: &App| app.world().resource::<WorldChanges>().built(crossing.of).spans;
        let edge = |from: u8| f64::from(from) * long;
        let (first, last) = (known.bridge.over.trailing_zeros() as u8, 31 - known.bridge.over.leading_zeros() as u8);
        for k in first..=last {
            // The last two are laid from the other shore, the last of the bridge first
            let (span, on, ahead) = if k + 2 > last { (2 * last - 1 - k, edge(2 * last - k) + 0.6, false) } else { (k, edge(k) - 0.6, true) };
            let before = laid(&app);
            stand(&mut app, player, &crossing, on.clamp(0.0, crossing.long()), ahead);
            build(&mut app, player);
            assert_eq!(laid(&app), before | 1 << span, "span {span} laid from {on:.1}");
        }
        assert!(known.built(app.world().resource::<WorldChanges>().built(crossing.of)).whole());
        let left = 400 - 2 * TOWER.wood - SPAN.wood * spans;
        assert_eq!(wood(&app, player), left);

        let map = app.world().resource::<Map>().clone();
        let told: HashSet<Qrz> = app.world().resource::<Messages<Do>>().iter_current_update_messages().filter_map(|message| if let Event::Decked { decks, .. } = &message.event { Some(decks.iter().map(|(tile, _)| *tile)) } else { None }).flatten().collect();
        assert_eq!(told, known.decks.iter().map(|(tile, ..)| *tile).collect());
        assert!(told.iter().all(|&tile| map.decked(tile)));

        stand(&mut app, player, &crossing, 1.0, true);
        build(&mut app, player);
        assert_eq!(wood(&app, player), left, "a whole bridge takes no more");

        let islands = app.world().resource::<Islands>().clone();
        let again = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
        let mut sent = 0;
        for chunk in told.iter().map(|&tile| loc_to_chunk(tile)).collect::<HashSet<ChunkId>>() {
            sent += merge_and_pack(&generate_chunk(chunk, &islands), &again, app.world().resource::<WorldChanges>()).2.len();
        }
        assert_eq!((sent, told.iter().filter(|&&tile| again.decked(tile)).count()), (told.len(), told.len()), "the chunks built since have its deck");
    }

    /// A map carried to a whole bridge's landing has a way over it for a wagon, and one carried there
    /// before it was whole has none.
    #[test]
    fn a_wagons_way_goes_over_a_bridge_once_it_is_whole() {
        use crate::systems::charts::Charts;
        use common_bevy::chart::Chart;
        let (mut app, player, crossing) = beside_a_crossing(400);
        let islands = app.world().resource::<Islands>().clone();
        // A map charts whole chunks as far as it sees
        let (map, about) = (app.world().resource::<Map>().clone(), Bridge::at(&crossing));
        for chunk in common_bevy::chunk::calculate_visible_chunks(loc_to_chunk(about), 6) {
            merge_and_pack(&generate_chunk(chunk, &islands), &map, app.world().resource::<WorldChanges>());
        }
        hang(&mut app, player, &crossing);
        let known = app.world().resource::<Bridges>().known[&crossing.of].clone();
        let ends = crossing.ends.map(|(x, y)| world::world_to_hex(x, y)).map(|(q, r)| map.stood(Qrz { q, r, z: about.z + 1 }).expect("a landing"));
        let mut charts = Charts::default();
        let mut charted = |number: u32| {
            charts.chart(number, &map, &|tile| islands.made(tile), ends[0] + Qrz::Z);
            charts.map(number).and_then(|chart: &Chart| chart.way(ends[0], ends[1]))
        };
        assert!(charted(1).is_none(), "a way over a bridge with no deck");
        for (tile, fine, _) in known.decks {
            map.deck(tile, fine, crate::systems::gathering::BARE);
        }
        let mut charts = Charts::default();
        charts.chart(2, &map, &|tile| islands.made(tile), ends[0] + Qrz::Z);
        assert!(charts.map(2).and_then(|chart| chart.way(ends[0], ends[1])).is_some(), "no way over a whole bridge");
    }

    /// With too little wood nothing is placed or spent, and what is placed is built only from beside
    /// it.
    #[test]
    fn a_piece_not_paid_for_is_not_built() {
        let (mut app, player, crossing) = beside_a_crossing(TOWER.wood - 1);
        stand(&mut app, player, &crossing, 1.0, true);
        build(&mut app, player);
        assert_eq!((app.world().resource::<WorldChanges>().built(crossing.of), wood(&app, player)), (Built::default(), TOWER.wood - 1));

        app.world_mut().get_mut::<Inventory>(player).unwrap().add(Stack { kind: WOOD, count: 5 });
        // Placed from across the landing it is not worked on, but kept, until its builder is by it
        let far = |app: &mut App, on: f64| {
            stand(app, player, &crossing, on, true);
            app.world().get::<Hands>(player).unwrap().placed.is_some()
        };
        far(&mut app, -4.0);
        build(&mut app, player);
        let built = |app: &App| app.world().resource::<WorldChanges>().built(crossing.of);
        assert_eq!((built(&app), wood(&app, player), app.world().get::<Hands>(player).unwrap().work.is_some()), (Built::default(), TOWER.wood + 4, false));
        assert!(far(&mut app, 1.0), "what was placed is kept as its builder walks to it");
        work(&mut app, 60_000);
        assert_eq!((built(&app), wood(&app, player)), (Built { towers: 0b01, spans: 0 }, 4));
        assert!(app.world().get::<Hands>(player).unwrap().placed.is_none());
    }

    /// What is dropped on a deck lies there, and is there in the chunk as it is built again.
    #[test]
    fn a_pile_lies_on_a_deck() {
        let (mut app, player, crossing) = beside_a_crossing(400);
        app.init_resource::<crate::systems::gathering::Piles>();
        app.init_resource::<combat::RunTime>();
        hang(&mut app, player, &crossing);
        let first = app.world().resource::<Bridges>().known[&crossing.of].bridge.over.trailing_zeros() as f64;
        stand(&mut app, player, &crossing, first * crossing.long() / f64::from(crossing.spans()) - 0.6, true);
        build(&mut app, player);
        let deck = app.world().resource::<Bridges>().known[&crossing.of].decks.iter().find(|(tile, ..)| app.world().resource::<Map>().decked(*tile)).unwrap().0;
        let lot = Stack { kind: WOOD, count: 3 };
        let lain = app.world_mut().run_system_once(move |mut looters: crate::systems::gathering::Looters| looters.lay(lot, deck + Qrz::Z, (deck.q, deck.r), Vec2::ZERO, None)).unwrap();
        assert_eq!(lain.map(|(tile, _)| tile), Some(deck));
        let changes = app.world().resource::<WorldChanges>();
        assert!(changes.get(deck).is_some_and(|cover| cover != common::Cover::NONE) && !changes.open(deck));
        let again = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
        merge_and_pack(&generate_chunk(loc_to_chunk(deck), app.world().resource::<Islands>()), &again, changes);
        assert_eq!(Some(again.cover_on(deck)), changes.get(deck));
    }
}
