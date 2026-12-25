//! A blow: it names no target and lands on every foe in its sweep, but for
//! those a body hides from its user. What answers it is where its foe stands
//! as it lands, and the parry. A burst (`AbilityType::bursts`) lands on whoever
//! is on its ground, hidden or not, and only leaving it answers it.

use common_bevy::{
    components::{behaviour::Side, status::Block, Loc},
    message::{AbilityType, Outcome, Sweep},
    systems::targeting::Ground,
};
use bevy::{math::Vec3Swizzles, prelude::*};
use qrz::{Convert, Qrz};

use super::{Abilities, Blow, Cast};
use crate::landing;

/// Milliseconds a rush takes over each tile it covers
const RUSH_MS: u16 = 60;

/// Milliseconds a spring clear takes over each tile it covers
const SPRING_MS: u16 = 90;

/// Lands `cast`'s blow on every foe its sweep covers and no body hides, each
/// an attack of its own, harder by its user's Force and strength
/// (`Cast::strength`). A Rush then carries its user to the last free tile
/// before the first it struck, or its whole reach, and a Flurry clear.
pub fn strike(abilities: &mut Abilities, cast: &Cast) {
    let tuning = *abilities.tuning;
    let (Some(sweep), Some(side)) = (cast.ability.sweep(&tuning), cast.side) else { return };
    let struck = struck(abilities, cast, side);
    let damage = cast.attrs.base_potency(&tuning) * cast.attrs.force(&tuning) * cast.strength * tuning.damage(cast.ability);
    for &(foe, _) in &struck {
        abilities.attack(cast, foe, Blow { damage, ..Blow::default() });
    }
    if struck.is_empty() {
        abilities.told(cast.ent, cast.ability, None, 0.0, Outcome::Missed);
    }
    if !abilities.lives(cast.ent) {
        return;
    }
    match cast.ability {
        AbilityType::Rush => rush(abilities, cast, sweep, side, struck.first().map(|&(_, at)| at)),
        AbilityType::Flurry => spring(abilities, cast),
        _ => {}
    }
}

/// Springs `cast`'s user clear of the foe it struck at, facing it still,
/// inside its leash: far enough off for the rush its cycle has next, and the
/// sign that it comes
fn spring(abilities: &mut Abilities, cast: &Cast) {
    let Some((&from, ..)) = cast.target.and_then(|foe| abilities.actors.get(foe).ok()) else { return };
    let tiles = common_bevy::components::tiles(abilities.tuning.flurry_clear);
    if let Some(landing) = crate::leap::away(&abilities.map, *cast.loc, *from, tiles, abilities.leash(cast.ent)) {
        let ms = SPRING_MS * cast.loc.flat_distance(&landing) as u16;
        crate::leap::slide(cast.ent, landing, ms, None, &mut abilities.commands, &mut abilities.writer);
    }
}

/// Everyone `cast`'s blow lands on and where on each, nearest first: an
/// actor, or a rune, which a blow strikes down as every attack does. One that
/// lies on several tiles is struck once, on the nearest the blow lands on. The
/// tree says who is about and each one's own body where it is: one that has
/// stepped since the tree was brought up is judged where it stepped to.
fn struck(abilities: &Abilities, cast: &Cast, side: Side) -> Vec<(Entity, Loc)> {
    let hostile = |other: Entity| abilities.actors.get(other).ok().and_then(|(_, _, _, side, ..)| side.copied())
        .or_else(|| abilities.rune_sides.get(other).ok().copied())
        .is_some_and(|theirs| side.is_hostile_to(theirs));
    let body: Vec<Loc> = abilities.lain.get(cast.ent).map_or(vec![cast.loc], |body| body.tiles().collect());
    let Some(ground) = Ground::of(cast.ability, body.into_iter(), cast.heading.as_ref(), &abilities.tuning) else { return Vec::new() };
    let from = ground.from();
    let lands = |whose: Entity, at: Loc| ground.covers(at)
        && (cast.ability.bursts() || abilities.hider(from, at, side, whose).is_none());
    let met = |other: Entity| -> Option<Loc> {
        if let Ok((_, &at, _)) = abilities.runes.get(other) {
            return lands(other, at).then_some(at);
        }
        let body = abilities.lain.get(other).ok().filter(|_| abilities.lives(other))?;
        let on = body.tiles().filter(|&at| lands(other, at)).min_by_key(|at| from.flat_distance(at));
        on
    };
    let mut struck: Vec<(Entity, Loc)> = abilities.nntree.within_tiles(from, ground.within() as i64 + 3)
        .filter(|nn| nn.ent != cast.ent && hostile(nn.ent))
        .filter_map(|nn| Some((nn.ent, met(nn.ent)?)))
        .collect();
    struck.sort_by_key(|&(ent, at)| (from.flat_distance(&at), ent));
    struck
}

/// Carries `cast`'s user over the ground at `met`, the nearest it struck, up
/// to the tile before it, or with none struck its whole reach the way it
/// faces: a step at a time, inside its leash and onto no tile a foe's body
/// shuts, so it goes through no one it missed.
fn rush(abilities: &mut Abilities, cast: &Cast, sweep: Sweep, side: Side, met: Option<Loc>) {
    let Some(heading) = cast.heading else { return };
    let to = met.map_or_else(|| {
        let tile = (abilities.map.convert(Qrz { q: 1, r: 0, z: 0 }) - abilities.map.convert(Qrz::default())).xz().length();
        let way = heading.to_world_dir() * tile * (sweep.reach + 1.0);
        let ahead: Qrz = abilities.map.convert(Vec3::new(way.x, 0.0, way.y));
        *cast.loc + Qrz { z: 0, ..ahead }
    }, |met| *met);
    let mut at = *cast.loc;
    for _ in 0..sweep.reach.round() as i32 {
        let Some(next) = crate::leap::toward(&abilities.map, at, to, 1, abilities.leash(cast.ent)) else { break };
        if abilities.held.shuts(next, side, &abilities.map) {
            break;
        }
        at = next;
    }
    if at != *cast.loc {
        let ms = RUSH_MS * cast.loc.flat_distance(&at) as u16;
        crate::leap::slide(cast.ent, at, ms, None, &mut abilities.commands, &mut abilities.writer);
    }
}

/// A parry goes up as it is pressed, for `Tuning::parry_secs`, and stops
/// every blow that lands from ahead of its user meanwhile
/// (`Abilities::attack`). It is under way for `Tuning::parry_open_secs`
/// more, when its user can do nothing else, unless it stops one, which ends
/// it ([`parried`]).
pub fn raise(abilities: &mut Abilities, ent: Entity) {
    let block = Block { ability: AbilityType::Parry, attacks: u8::MAX, remaining: abilities.tuning.parry_secs, power: 0.0 };
    landing::update(ent, &mut abilities.statuses, &mut abilities.writer, |status| status.block = Some(block));
}

/// `ent`'s parry stopped a blow of `striker`'s: that one's guard is drained
/// by it, and `ent` is free to act, its parry still up for whatever lands
/// with that blow.
pub fn parried(abilities: &mut Abilities, ent: Entity, striker: Entity) {
    let guard = abilities.tuning.parry_guard;
    abilities.free(ent, AbilityType::Parry, striker);
    abilities.unguard(striker, guard);
}

#[cfg(test)]
mod tests {
    use bevy::time::TimeUpdateStrategy;
    use common_bevy::{
        components::{
            activation::Cycle, entity_type::{actor::ActorIdentity, decorator::Decorator, EntityType}, heading::Heading,
            loadout::Loadout, position::Position, resources::{CombatState, Health}, AirTime, Turn,
        },
        archetype::EnemyArchetype,
        message::{Do, Event},
        moment::Moment,
        plugins::nntree::{NNTreePlugin, NearestNeighbor},
        resources::map::Map,
        systems::combat::resources::Fighter,
        tuning::Tuning,
    };

    use super::*;

    const STEP: std::time::Duration = std::time::Duration::from_millis(16);

    /// A wild dog's fight with a player that stands where it is and does
    /// nothing, on ground whose levels are `level`, for `secs`: each blow the
    /// dog began, how far off it stood then, and when. The dog starts on the
    /// ground at `(-8, 0)`.
    fn stood_against(secs: f32, level: impl Fn(i32, i32) -> i32) -> Vec<(AbilityType, i32, Moment)> {
        fought(secs, (-8, 0), level, false).0
    }

    /// A fight of a player's, standing at the origin, with a wild dog that starts
    /// at `from`, on ground whose levels are `level`: the player and where it
    /// stands
    fn staged(from: (i32, i32), level: impl Fn(i32, i32) -> i32) -> (App, Entity, Loc) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, NNTreePlugin, crate::BehaviourPlugin, crate::CombatPlugin));
        app.insert_resource(TimeUpdateStrategy::ManualDuration(STEP));
        app.insert_resource(Time::<Fixed>::from_duration(STEP));
        let ground = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
        for (q, r) in (-30..=30).flat_map(|q| (-30..=30).map(move |r| (q, r))) {
            ground.insert(Qrz { q, r, z: level(q, r) }, EntityType::Decorator(Decorator::default()));
        }
        app.insert_resource(ground);
        let stands = Qrz { q: 0, r: 0, z: level(0, 0) + 1 };
        app.insert_resource(common_bevy::components::resources::SpawnPoint(stands));
        app.add_systems(Update, (crate::actor::update, crate::actor::lie).chain());
        let at = Loc::new(stands);
        let tuning = Tuning::DEFAULT;
        let one = app.world_mut().spawn((
            at, Side::PLAYERS, Fighter::new(&tuning, default(), Moment::ZERO), Loadout::DEFAULT, Heading::default(), Turn::default(), Position::at_tile(stands), AirTime::default(),
        )).id();
        app.world_mut().entity_mut(one).insert(NearestNeighbor::new(one, at));
        app.world_mut().run_system_cached_with(|In((tuning, (q, r), z)): In<(Tuning, (i32, i32), i32)>, mut commands: Commands, time: Res<Time>| {
            crate::engagement::spawn_engagement(&tuning, Qrz { q, r, z: z + 1 }, ActorIdentity::Npc(EnemyArchetype::Berserker), Side::WILD, 10, 25, 1, |_, _| z, &mut commands, &time);
        }, (tuning, from, level(from.0, from.1))).unwrap();
        (app, one, at)
    }

    /// [`stood_against`], the player turned to the dog all through, and where it
    /// `parries` with a parry up for every blow; and how each blow ended.
    fn fought(secs: f32, from: (i32, i32), level: impl Fn(i32, i32) -> i32, parries: bool) -> (Vec<(AbilityType, i32, Moment)>, Vec<(AbilityType, Outcome)>) {
        let (mut app, one, at) = staged(from, level);
        let (mut began, mut ended) = (Vec::new(), Vec::new());
        let mut parry: Option<Moment> = None;
        for _ in 0..(secs / STEP.as_secs_f32()) as usize {
            let now = app.world().resource::<crate::RunTime>().now(app.world().resource::<Time>());
            if let Some(at) = parry.take_if(|at| *at <= now + STEP) {
                app.world_mut().write_message(common_bevy::message::Try { event: Event::UseAbility { ent: one, ability: AbilityType::Parry, target: None, at } });
            }
            app.update();
            if let Some(heading) = app.world_mut().query_filtered::<&Loc, With<crate::behaviour::Bar>>().iter(app.world()).next().and_then(|dog| Heading::between(*at, **dog)) {
                *app.world_mut().get_mut::<Heading>(one).unwrap() = heading;
            }
            app.world_mut().get_mut::<Health>(one).unwrap().state = 1000.0;
            let said: Vec<Event> = app.world_mut().resource_mut::<Messages<Do>>().drain().map(|message| message.event).collect();
            for event in said {
                if let Event::Resolved { ent, ability, outcome, .. } = event {
                    ended.extend((ent != one).then_some((ability, outcome)));
                }
                let Event::Activate { ent, activation } = event else { continue };
                if ent == one {
                    continue;
                }
                if parries {
                    app.world_mut().get_mut::<common_bevy::components::resources::Endurance>(one).unwrap().state = 100.0;
                    app.world_mut().get_mut::<common_bevy::components::resources::Guard>(ent).unwrap().state = 100.0;
                    let at = activation.ends() - std::time::Duration::from_millis(120);
                    parry = Some(at);
                }
                assert!(app.world().get::<CombatState>(one).unwrap().in_combat, "the fight is on before the first blow");
                began.push((activation.ability, app.world().get::<Loc>(ent).unwrap().flat_distance(&at), activation.began));
            }
            let mut dogs = app.world_mut().query_filtered::<&Loc, With<Cycle>>();
            let on = dogs.iter(app.world()).filter(|loc| loc.flat_distance(&at) == 0).count();
            assert_eq!(on, 1, "no foe comes onto the player's tile");
            let mut shuts = app.world_mut().query_filtered::<(&Loc, &common_bevy::systems::bodies::Shut), With<crate::behaviour::Bar>>();
            for (&dog, shut) in shuts.iter(app.world()).filter(|(dog, _)| dog.flat_distance(&at) == 1 && (dog.z - at.z).abs() < 4) {
                assert!(shut.holds(*at) || !app.world().get::<CombatState>(one).unwrap().in_combat, "beside its foe at {dog:?} it has that tile shut: {shut:?}, {:?}", app.world().get::<CombatState>(one));
            }
        }
        (began, ended)
    }

    /// Whichever way the dog comes from, along the grid's lines or between
    /// them, on the level and on a slope.
    #[test]
    fn a_parry_in_time_stops_every_blow_of_the_cycle() {
        for from in [(-8, 0), (-7, 5), (-3, 9), (1, -8), (5, -9)] {
            for level in [|_: i32, _: i32| 0, |q: i32, r: i32| (2 * r + q + 90) / 4] {
                let (began, ended) = fought(12.0, from, level, true);
                assert!(began.iter().any(|&(blow, ..)| blow == AbilityType::Rush), "from {from:?}: {began:?}");
                assert!(ended.iter().all(|&(_, outcome)| outcome == Outcome::Blocked), "from {from:?}: {ended:?}");
            }
        }
    }

    /// A salamander on its way to a player that stands at the origin, on ground
    /// whose levels are `level`: the player, where it stands, and the beast, its
    /// body straight behind it from `from`, going at the server's own tick
    fn beset(from: (i32, i32), level: impl Fn(i32, i32) -> i32) -> (App, Entity, Loc, Entity) {
        use common_bevy::{animal::Animal, components::{behind::Behind, entity_type::actor::{ActorImpl, Approach, Origin, Resilience}, AttackRange}};
        let (mut app, one, at) = staged(from, level);
        app.insert_resource(Time::<Fixed>::from_seconds(0.125));
        let beast = app.world_mut().query_filtered::<Entity, With<crate::behaviour::Bar>>().single(app.world()).unwrap();
        let (loc, heading) = (*app.world().get::<Loc>(beast).unwrap(), Heading::between(Qrz { q: from.0, r: from.1, z: 0 }, Qrz::default()).unwrap());
        let heading = Heading::from_hex(heading.hex_dir());
        let body = ActorIdentity::Animal(Animal::Salamander);
        let lies = Behind::laid(loc, heading, body.length().unwrap(), app.world().resource::<Map>());
        let typ = EntityType::Actor(ActorImpl::new(Origin::Evolved, Approach::Direct, Resilience::Vital, body));
        let turn = Turn { heading, trunk: heading.radians(), ..Turn::default() };
        app.world_mut().entity_mut(beast).insert((typ, crate::behaviour::Bar(vec![AbilityType::Snap, AbilityType::Swipe]), AttackRange(1), heading, turn, lies));
        (app, one, at, beast)
    }

    /// Every tile it lies on, its front's first
    fn lies(app: &App, ent: Entity) -> Vec<Loc> {
        common_bevy::systems::bodies::lain(*app.world().get::<Loc>(ent).unwrap(), app.world().get::<common_bevy::components::behind::Behind>(ent)).collect()
    }

    /// The blows `beast` strikes in `secs`, each with where it stood as it
    /// began, whom it landed on and nobody else, while `then` moves whom it
    /// will: told after each blow how many have been struck. No blow kills, and
    /// it stands and faces where it did until each lands.
    fn blows_of(app: &mut App, beast: Entity, secs: f32, mut then: impl FnMut(&mut App, usize)) -> Vec<(AbilityType, Loc, Vec<Entity>)> {
        use common_bevy::components::activation::Activating;
        let mut struck: Vec<(AbilityType, Loc, Vec<Entity>)> = Vec::new();
        let mut wound: Option<(Loc, Heading)> = None;
        for _ in 0..(secs / STEP.as_secs_f32()) as usize {
            app.update();
            let mut players = app.world_mut().query_filtered::<&mut Health, With<Loadout>>();
            players.iter_mut(app.world_mut()).for_each(|mut health| health.state = 1000.0);
            let pose = (*app.world().get::<Loc>(beast).unwrap(), *app.world().get::<Heading>(beast).unwrap());
            match app.world().get::<Activating>(beast).unwrap().0 {
                Some(_) => assert_eq!(*wound.get_or_insert(pose), pose, "it stands and faces where it did until the blow lands"),
                None => wound = None,
            }
            let said: Vec<Event> = app.world_mut().resource_mut::<Messages<Do>>().drain().map(|message| message.event).collect();
            let before = struck.len();
            for event in said {
                if let Event::Resolved { ent, ability, target, outcome, dot: false, .. } = event {
                    if ent != beast { continue }
                    if struck.len() == before {
                        struck.push((ability, pose.0, Vec::new()));
                    }
                    struck.last_mut().unwrap().2.extend(target.filter(|_| outcome == Outcome::Landed));
                }
            }
            if struck.len() > before {
                then(app, struck.len());
            }
        }
        struck
    }

    fn put(app: &mut App, ent: Entity, tile: Loc) {
        app.world_mut().entity_mut(ent).insert((tile, Position::at_tile(*tile)));
    }

    /// Whichever tile beside a salamander a player goes to and stands on, on
    /// level ground or a slope, its next bite and its next swipe both land
    /// there, in their turn, and on: it comes round for each. No tile by it is
    /// safe.
    #[test]
    fn a_long_body_brings_every_blow_to_bear_wherever_beside_it_its_foe_stands() {
        let level: [fn(i32, i32) -> i32; 2] = [|_, _| 0, |q, r| (2 * r + q + 90) / 4];
        for n in 0..12 {
            for (from, level) in [((-8, 0), level[0]), ((2, 6), level[1])] {
                let (mut app, one, _, beast) = beset(from, level);
                let struck = blows_of(&mut app, beast, 26.0, |app, struck| {
                    if struck != 2 { return }
                    let body = lies(app, beast);
                    let mut beside: Vec<Loc> = Vec::new();
                    for tile in body.iter().flat_map(|part| part.ring(1)).filter(|tile| body.iter().all(|part| part.flat_distance(tile) > 0)) {
                        let tile = Loc::new(app.world().resource::<Map>().stood(tile).unwrap() + Qrz::Z);
                        if !beside.contains(&tile) { beside.push(tile) }
                    }
                    put(app, one, beside[n % beside.len()]);
                });
                assert!(struck.len() >= 5, "tile {n}: {struck:?}");
                assert!(struck.iter().enumerate().all(|(i, (blow, _, on))| *blow == [AbilityType::Snap, AbilityType::Swipe][i % 2] && on.contains(&one)), "tile {n}: {struck:?}");
            }
        }
    }

    /// From one blow to the next a salamander comes round in one go, whichever
    /// way it came and wherever its foe steps to meanwhile, out of reach of its
    /// jaws: it neither stops at the bends of its way nor sways between two.
    #[test]
    fn a_long_body_comes_round_without_a_stop() {
        use common_bevy::components::activation::Activating;
        let (mut stops, mut blows) = (0, 0);
        for (n, from) in [(-8, 0), (-7, 5), (-3, 9), (1, -8), (5, -9), (8, -3)].into_iter().enumerate() {
            let (mut app, one, at, beast) = beset(from, |_, _| 0);
            let place = |app: &App| *app.world().get::<Position>(beast).unwrap();
            // How many frames since it last moved, and none before it has since a blow
            let (mut last, mut still, mut strikes) = (place(&app), None, false);
            for frame in 0..(24.0 / STEP.as_secs_f32()) as usize {
                app.update();
                app.world_mut().get_mut::<Health>(one).unwrap().state = 1000.0;
                app.world_mut().resource_mut::<Messages<Do>>().drain().count();
                let body = lies(&app, beast);
                let here = *app.world().get::<Loc>(one).unwrap();
                if n % 2 == 1 && frame % 40 == 0 && body[0].flat_distance(&here) <= 1 {
                    let free = here.ring(1).into_iter().map(Loc::new).filter(|tile| tile.flat_distance(&at) < 12 && body.iter().all(|part| part.flat_distance(tile) > 0));
                    let away = free.max_by_key(|tile| body[0].flat_distance(tile)).unwrap();
                    put(&mut app, one, away);
                }
                let striking = app.world().get::<Activating>(beast).unwrap().0.is_some();
                blows += (striking && !strikes) as u32;
                strikes = striking;
                let now = place(&app);
                match std::mem::replace(&mut last, now) == now {
                    _ if striking => still = None,
                    true => still = still.map(|frames: u32| frames + 1),
                    false => stops += still.replace(0).is_some_and(|frames| STEP * frames > std::time::Duration::from_millis(200)) as u32,
                }
            }
        }
        assert!(blows > 30 && 5 * stops < blows, "it stopped {stops} times on its way to {blows} blows");
    }

    /// With no room to bring its tail round, up a dead end a tile wide, the
    /// swipe's turn passes and it bites again.
    #[test]
    fn a_blow_a_long_body_cannot_bring_to_bear_is_passed_over() {
        let (mut app, one, _, beast) = beset((-8, 0), |q, r| if r == 0 && q <= 0 { 0 } else { 9 });
        let struck = blows_of(&mut app, beast, 24.0, |_, _| {});
        assert!(struck.len() >= 3 && struck.iter().all(|(blow, _, on)| *blow == AbilityType::Snap && on == &[one]), "{struck:?}");
    }

    /// A swipe comes for whoever is on its ground: with one beside its tail it
    /// keeps its jaws to the one it chases, and stands where it is.
    #[test]
    fn a_long_body_swipes_where_it_stands_with_anyone_by_its_tail() {
        let (mut app, one, _, beast) = beset((-8, 0), |_, _| 0);
        let (tuning, far) = (Tuning::DEFAULT, Loc::new(Qrz { q: 0, r: 20, z: 1 }));
        let two = app.world_mut().spawn((
            far, Side::PLAYERS, Fighter::new(&tuning, default(), Moment::ZERO), Loadout::DEFAULT, Heading::default(), Turn::default(), Position::at_tile(*far), AirTime::default(),
        )).id();
        app.world_mut().entity_mut(two).insert(NearestNeighbor::new(two, far));
        let struck = blows_of(&mut app, beast, 20.0, |app, struck| {
            if struck == 1 {
                let body = lies(app, beast);
                let tail = body[2].ring(1).into_iter().map(Loc::new).find(|tile| body.iter().all(|part| part.flat_distance(tile) > 0) && body[1].flat_distance(tile) == 1).unwrap();
                put(app, two, tail);
            }
        });
        assert!(struck.len() >= 6, "{struck:?}");
        for (i, (blow, at, on)) in struck.iter().enumerate() {
            let (expects, whom) = [(AbilityType::Snap, one), (AbilityType::Swipe, two)][i % 2];
            assert!((*blow, on.as_slice(), *at) == (expects, &[whom][..], struck[0].1), "{struck:?}");
        }
    }

    /// Over a player at the bottom of a hole a tile wide a salamander snaps only
    /// once it hangs there, and every snap lands.
    #[test]
    fn a_long_body_bites_down_a_hole_once_it_hangs_there() {
        use common_bevy::systems::movement::left_to_hang;
        for deep in [2, 3, 4] {
            let (mut app, one, at, beast) = beset((-8, 0), move |q, r| if (q, r) == (0, 0) { 0 } else { deep });
            let mut snaps: Vec<Outcome> = Vec::new();
            for _ in 0..(24.0 / STEP.as_secs_f32()) as usize {
                app.update();
                app.world_mut().get_mut::<Health>(one).unwrap().state = 1000.0;
                let said: Vec<Event> = app.world_mut().resource_mut::<Messages<Do>>().drain().map(|message| message.event).collect();
                for event in said {
                    match event {
                        Event::Activate { ent, .. } if ent == beast => {
                            let position = *app.world().get::<Position>(beast).unwrap();
                            assert_eq!(app.world().get::<Loc>(beast).unwrap().flat_distance(&at), 0, "{deep} deep it strikes from the rim");
                            assert_eq!(left_to_hang(position, app.world().resource::<Map>()), None, "{deep} deep it strikes on its way down");
                        }
                        Event::Resolved { ent, ability: AbilityType::Snap, outcome, dot: false, .. } if ent == beast => snaps.push(outcome),
                        _ => {}
                    }
                }
            }
            assert!(snaps.len() > 2 && snaps.iter().all(|&outcome| outcome == Outcome::Landed), "{deep} deep: {snaps:?}");
        }
    }

    /// From the top of a cliff no creature drops, over a player at its foot, it
    /// comes down by the way round.
    #[test]
    fn a_wild_dog_over_a_cliff_comes_round_to_its_foe() {
        // A cliff along q = -1, running out down a slope to the south
        let level = |q: i32, r: i32| if q <= -1 { (8 - (r - 4).max(0)).clamp(0, 8) } else { 0 };
        assert!(!stood_against(20.0, level).is_empty());
    }

    #[test]
    fn a_wild_dog_strikes_its_cycle_over_and_over_and_stands_winded_behind_it() {
        use AbilityType::{Bite, Flurry, Rush};
        let tuning = Tuning::DEFAULT;
        let began = stood_against(24.0, |_, _| 0);
        let struck: Vec<AbilityType> = began.iter().map(|&(blow, ..)| blow).collect();
        let cycle = [Bite, Bite, Flurry, Rush];
        assert!(struck.len() >= 2 * cycle.len(), "{began:?}");
        assert!(struck.iter().enumerate().all(|(i, blow)| *blow == cycle[i % 4]), "{struck:?}");
        for (i, &(blow, off, at)) in began.iter().enumerate() {
            match blow {
                Rush => assert!(off > 1, "it springs clear before it rushes: {off}"),
                _ => assert_eq!(off, 1, "{blow:?} from beside its foe"),
            }
            if let Some(&(.., next)) = began.get(i + 1) {
                let blow = tuning.blow(blow).unwrap();
                assert!(next.since(at).as_secs_f32() >= blow.activation + blow.rest - 0.05);
            }
        }
    }
}
