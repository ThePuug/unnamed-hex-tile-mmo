//! A blow: it names no target and lands on every foe in its sweep, whoever
//! stands before another. What answers it is where its foe stands as it lands,
//! and a parry, its foe's own or a friend's beside that one ([`parriers`]). A
//! burst (`AbilityType::bursts`) only leaving its ground answers.

use common_bevy::{
    commitment::{rung, Commitment},
    components::{behaviour::Side, status::{Block, Stance, Timed}, tiles, Loc},
    message::{AbilityType, Outcome, Sweep},
    resources::map::Map,
    systems::targeting::{flanked, Ground},
};
use bevy::{math::Vec3Swizzles, prelude::*};
use qrz::{Convert, Qrz};

use super::{Abilities, Blow, Cast};
use crate::{landing, leap::{away, round, slide, toward, Leash}};

/// Milliseconds a rush takes over each tile it covers
const RUSH_MS: u16 = 60;

/// Milliseconds a spring clear, or a step round a foe, takes over each tile
const SPRING_MS: u16 = 90;

/// Lands `cast`'s blow on every foe its sweep covers, each an attack of its
/// own, harder by its user's Force and strength (`Cast::strength`), but for
/// those a parry saves. What else the blow does comes behind that: a Slam slows
/// whom it landed on, a Rush carries its user to the last free tile before the
/// first it struck, or its whole reach, a Flurry and a Nick carry it clear, a
/// Slip round its foe, and a Fade clear and out of sight.
pub fn strike(abilities: &mut Abilities, cast: &Cast) {
    let tuning = *abilities.tuning;
    let (Some(sweep), Some(side)) = (cast.ability.sweep(&tuning), cast.side) else { return };
    let struck = struck(abilities, cast, side);
    let damage = cast.attrs.base_potency(&tuning) * cast.attrs.force(&tuning) * cast.strength * tuning.damage(cast.ability);
    let parriers = parriers(abilities, cast, side, &struck);
    for &(foe, at) in &struck {
        let parried = parriers.iter().any(|&(_, by)| saves(by, at, &tuning));
        let outcome = abilities.attack(cast, foe, Blow { damage, parried, ..Blow::default() });
        if cast.ability == AbilityType::Slam && outcome == Outcome::Landed {
            abilities.slow(foe, tuning.slam_slow, tuning.slam_slow_secs * cast.attrs.grasp(&tuning));
        }
    }
    if struck.is_empty() {
        abilities.told(cast.ent, cast.ability, None, 0.0, Outcome::Missed);
    }
    parried(abilities, cast.ent, &parriers);
    if !abilities.lives(cast.ent) {
        return;
    }
    match cast.ability {
        AbilityType::Rush => rush(abilities, cast, sweep, side, struck.first().map(|&(_, at)| at)),
        AbilityType::Flurry | AbilityType::Nick => spring(abilities, cast, side),
        AbilityType::Slip => slip(abilities, cast, side),
        AbilityType::Fade => {
            spring(abilities, cast, side);
            // The blow it strikes out of hiding is as heavy as it is authored
            let hidden = Timed { pace: 0.0, remaining: tuning.fade_secs };
            landing::update(cast.ent, &mut abilities.statuses, &mut abilities.writer, |status| {
                status.take(Stance::Lurk, hidden);
            });
        }
        _ => {}
    }
}

/// Springs `cast`'s user clear of the foe it struck at, facing it still: the
/// sign of what its cycle has next
fn spring(abilities: &mut Abilities, cast: &Cast, side: Side) {
    let Some((&from, ..)) = cast.target.and_then(|foe| abilities.actors.get(foe).ok()) else { return };
    let steps = tiles(abilities.tuning.spring_clear);
    carry(abilities, cast, side, steps, SPRING_MS, None, |map, at, leash| away(map, at, *from, 1, leash));
}

/// Carries `cast`'s user round the foe it struck at, on that one's ring, the
/// shorter way toward its back
fn slip(abilities: &mut Abilities, cast: &Cast, side: Side) {
    let Some((&center, _, Some(&heading), ..)) = cast.target.and_then(|foe| abilities.actors.get(foe).ok()) else { return };
    let back = *center + heading.reversed().hex_dir() * cast.loc.flat_distance(&center).max(1);
    let steps = tiles(abilities.tuning.slip_steps);
    carry(abilities, cast, side, steps, SPRING_MS, Some(*center), |map, at, leash| round(map, at, *center, back, 1, leash));
}

/// Carries `cast`'s user up to `steps` tiles over the ground, each where
/// `step` takes it from the last, in `ms` a tile, round `around` where given:
/// inside its leash and onto no tile a foe's body shuts.
fn carry(abilities: &mut Abilities, cast: &Cast, side: Side, steps: usize, ms: u16, around: Option<Qrz>, step: impl Fn(&Map, Qrz, Option<Leash>) -> Option<Qrz>) {
    let leash = abilities.leash(cast.ent);
    let (mut at, mut gone) = (*cast.loc, 0);
    while gone < steps {
        let Some(next) = step(&abilities.map, at, leash).filter(|&next| !abilities.held.shuts(next, side, &abilities.map)) else { break };
        (at, gone) = (next, gone + 1);
    }
    if gone > 0 {
        slide(cast.ent, at, ms * gone as u16, around, &mut abilities.commands, &mut abilities.writer);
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
    let met = |other: Entity| -> Option<Loc> {
        if let Ok((_, &at, _)) = abilities.runes.get(other) {
            return ground.covers(at).then_some(at);
        }
        let body = abilities.lain.get(other).ok().filter(|_| abilities.lives(other))?;
        let on = body.tiles().filter(|&at| ground.covers(at)).min_by_key(|at| from.flat_distance(at));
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
/// faces, so it goes through no one it missed
fn rush(abilities: &mut Abilities, cast: &Cast, sweep: Sweep, side: Side, met: Option<Loc>) {
    let Some(heading) = cast.heading else { return };
    let to = met.map_or_else(|| {
        let tile = (abilities.map.convert(Qrz { q: 1, r: 0, z: 0 }) - abilities.map.convert(Qrz::default())).xz().length();
        let way = heading.to_world_dir() * tile * (sweep.reach + 1.0);
        let ahead: Qrz = abilities.map.convert(Vec3::new(way.x, 0.0, way.y));
        *cast.loc + Qrz { z: 0, ..ahead }
    }, |met| *met);
    carry(abilities, cast, side, sweep.reach.round() as usize, RUSH_MS, None, |map, at, leash| toward(map, at, to, 1, leash));
}

/// Whether a parry up at `by` stops a blow that lands at `at`: on its user, or
/// on one of its side beside it
fn saves(by: Loc, at: Loc, tuning: &common_bevy::tuning::Tuning) -> bool {
    by.distance(&at) <= tiles(tuning.parry_tiles) as i32
}

/// Everyone whose parry stops `cast`'s blow on someone of `struck`, and where
/// each stands: one of their side with a parry up, the blow's striker ahead of
/// it. No burst is stopped, and no rune is anyone to save.
fn parriers(abilities: &Abilities, cast: &Cast, side: Side, struck: &[(Entity, Loc)]) -> Vec<(Entity, Loc)> {
    if cast.ability.bursts() {
        return Vec::new();
    }
    let tuning = &*abilities.tuning;
    let parries = |ent: Entity| -> Option<Loc> {
        let (&at, _, heading, theirs, ..) = abilities.actors.get(ent).ok()?;
        let up = abilities.statuses.get(ent).ok()?.blocking().is_some_and(|block| block.ability == AbilityType::Parry);
        let ahead = || !flanked(heading, &at, &cast.loc);
        (up && theirs.is_some_and(|&theirs| side.is_hostile_to(theirs)) && abilities.lives(ent) && ahead()).then_some(at)
    };
    let mut parriers: Vec<(Entity, Loc)> = Vec::new();
    for &(_, at) in struck.iter().filter(|&&(ent, _)| !abilities.runes.contains(ent)) {
        // The first level of height between is free, which the tree counts
        for near in abilities.nntree.within_tiles(at, tiles(tuning.parry_tiles) as i64 + 1) {
            if parriers.iter().all(|&(ent, _)| ent != near.ent) {
                parriers.extend(parries(near.ent).filter(|&by| saves(by, at, tuning)).map(|by| (near.ent, by)));
            }
        }
    }
    parriers.sort_by_key(|&(ent, _)| ent);
    parriers
}

/// A parry goes up as it is pressed, for `Tuning::parry_secs`, and stops
/// every blow from ahead that lands on its user or a friend beside it meanwhile
/// ([`parriers`]). It is under way for `Tuning::parry_open_secs`
/// more, when its user can do nothing else, unless it stops one, which ends
/// it ([`parried`]).
pub fn raise(abilities: &mut Abilities, ent: Entity) {
    let block = Block { ability: AbilityType::Parry, attacks: u8::MAX, remaining: abilities.tuning.parry_secs, power: 0.0 };
    landing::update(ent, &mut abilities.statuses, &mut abilities.writer, |status| status.block = Some(block));
}

/// `ent` raises its guard for a Riposte it winds up over `length`: nothing
/// struck at it from ahead lands meanwhile (`Abilities::attack`). It goes
/// down as the activation ends (`Abilities::conclude`), which a setback puts
/// off by as much again at the most.
pub fn guard(abilities: &mut Abilities, ent: Entity, length: std::time::Duration) {
    let block = Block { ability: AbilityType::Riposte, attacks: u8::MAX, remaining: 2.0 * length.as_secs_f32(), power: 0.0 };
    landing::update(ent, &mut abilities.statuses, &mut abilities.writer, |status| status.block = Some(block));
}

/// The parries of `parriers` stopped one blow of `striker`'s: each of them is
/// free to act, its parry still up for whatever else lands, and has it count as
/// a load (`Abilities::load_counting`). The striker's guard is drained once,
/// by the parry that takes the most of it, which Orchestration's capstone has
/// take more for the load its user has counting.
fn parried(abilities: &mut Abilities, striker: Entity, parriers: &[(Entity, Loc)]) {
    let (tuning, now) = (*abilities.tuning, abilities.game_now());
    let mut drains = 0.0f32;
    for &(ent, _) in parriers {
        abilities.free(ent, AbilityType::Parry, striker);
        abilities.met(striker, ent);
        if let Ok(mut effort) = abilities.efforts.get_mut(ent) {
            effort.parried = Some(now);
        }
        let Ok((_, &attrs, ..)) = abilities.actors.get(ent) else { continue };
        let more = rung(tuning.orchestration_guard, tuning.orchestration_guard_step, attrs.rungs(Commitment::Orchestration).capstone);
        let load = if more > 0.0 { abilities.load_counting(ent, &attrs, AbilityType::Parry) } else { 0.0 };
        drains = drains.max(tuning.parry_guard * (1.0 + more * load));
    }
    abilities.unguard(striker, drains);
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

    /// The fight of one of `kind` with a player that stands where it is and
    /// does nothing, on ground whose levels are `level`, for `secs`: each blow
    /// it began, how far off it stood then, and when. It starts on the ground
    /// at `(-8, 0)`.
    fn stood_against(kind: EnemyArchetype, secs: f32, level: impl Fn(i32, i32) -> i32) -> Vec<(AbilityType, i32, Moment)> {
        fought(kind, secs, (-8, 0), level, false).0
    }

    /// A fight of a player's, standing at the origin, with one of `kind` that
    /// starts at `from`, on ground whose levels are `level`: the player and
    /// where it stands
    fn staged(kind: EnemyArchetype, from: (i32, i32), level: impl Fn(i32, i32) -> i32) -> (App, Entity, Loc) {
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
        app.world_mut().run_system_cached_with(|In((kind, tuning, (q, r), z)): In<(EnemyArchetype, Tuning, (i32, i32), i32)>, map: Res<Map>, mut commands: Commands, time: Res<Time>| {
            crate::engagement::spawn_engagement(&tuning, Qrz { q, r, z: z + 1 }, ActorIdentity::Npc(kind), Side::WILD, 10, 25, 1, &map, &mut commands, &time);
        }, (kind, tuning, from, level(from.0, from.1))).unwrap();
        (app, one, at)
    }

    /// [`stood_against`], the player turned to its foe all through, and where it
    /// `parries` with a parry up for every blow; and how each blow ended.
    fn fought(kind: EnemyArchetype, secs: f32, from: (i32, i32), level: impl Fn(i32, i32) -> i32, parries: bool) -> (Vec<(AbilityType, i32, Moment)>, Vec<(AbilityType, Outcome)>) {
        let (mut app, one, at) = staged(kind, from, level);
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

    /// Whichever way it comes from, along the grid's lines or between them, on
    /// the level and on a slope. A burst is answered by no parry.
    #[test]
    fn a_parry_in_time_stops_every_blow_of_every_cycle_and_no_burst() {
        for kind in EnemyArchetype::ALL {
            let last = *kind.profile().cycle.last().unwrap();
            for from in [(-8, 0), (-7, 5), (-3, 9), (1, -8), (5, -9)] {
                for level in [|_: i32, _: i32| 0, |q: i32, r: i32| (2 * r + q + 90) / 4] {
                    let (began, ended) = fought(kind, 12.0, from, level, true);
                    assert!(began.iter().any(|&(blow, ..)| blow == last), "{kind:?} from {from:?}: {began:?}");
                    assert!(ended.iter().all(|&(blow, outcome)| (outcome == Outcome::Blocked) != blow.bursts()), "{kind:?} from {from:?}: {ended:?}");
                }
            }
        }
    }

    /// A creature knows who fights it, by a blow either way or by a parry, for a
    /// while after the last; and no creature counts another.
    #[test]
    fn a_creature_knows_who_fights_it() {
        let (mut app, one, _) = staged(EnemyArchetype::Juggernaut, (-4, 0), |_, _| 0);
        app.update();
        let foe = app.world_mut().query_filtered::<Entity, With<crate::behaviour::Bar>>().single(app.world()).unwrap();
        let by = |app: &App, ent: Entity, later: u64| {
            let now = app.world().resource::<crate::RunTime>().now(app.world().resource::<Time>());
            app.world().get::<crate::landing::Fought>(ent).unwrap().by(now + std::time::Duration::from_secs(later)).collect::<Vec<_>>()
        };
        assert!(by(&app, foe, 0).is_empty(), "one that only stands there fights nothing");
        for _ in 0..(6.0 / STEP.as_secs_f32()) as usize {
            app.update();
            app.world_mut().get_mut::<Health>(one).unwrap().state = 1000.0;
        }
        assert_eq!(by(&app, foe, 0), vec![one], "struck at by it, it fights it");
        assert!(by(&app, foe, 120).is_empty(), "and no longer once it is long gone");
        assert!(by(&app, one, 0).is_empty());
    }

    /// A salamander on its way to a player that stands at the origin, on ground
    /// whose levels are `level`: the player, where it stands, and the beast, its
    /// body straight behind it from `from`, going at the server's own tick
    fn beset(from: (i32, i32), level: impl Fn(i32, i32) -> i32) -> (App, Entity, Loc, Entity) {
        use common_bevy::{animal::Animal, components::{behind::Behind, entity_type::actor::{ActorImpl, Approach, Origin, Resilience}, AttackRange}};
        let (mut app, one, at) = staged(EnemyArchetype::Berserker, from, level);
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
        for kind in EnemyArchetype::ALL {
            assert!(!stood_against(kind, 20.0, level).is_empty(), "{kind:?}");
        }
    }

    /// Its blows come in their one order, each once the last is rested from,
    /// with its foe in reach, and a rush from where it has sprung clear to.
    #[test]
    fn a_creature_strikes_its_cycle_over_and_over_and_stands_winded_behind_it() {
        for kind in EnemyArchetype::ALL {
            strikes_its_cycle(kind);
        }
    }

    /// A creature winding up a blow is turned to its foe wherever that goes,
    /// until the blow is set; from then on it holds its heading.
    #[test]
    fn a_creature_turns_with_its_foe_until_its_blow_is_set() {
        use common_bevy::components::activation::Activating;
        let set = Tuning::DEFAULT.set_secs;
        for kind in EnemyArchetype::ALL {
            let (mut app, one, _) = staged(kind, (-6, 0), |_, _| 0);
            let (mut turned, mut held) = (0, 0);
            let mut was: Option<(Heading, f32)> = None;
            for step in 0..(20.0 / STEP.as_secs_f32()) as usize {
                // Round and round where the fight began, faster than any creature turns by itself
                let round = Qrz { q: 0, r: 0, z: 1 }.ring(2);
                if step % 12 == 0 {
                    let at = round[step / 12 % round.len()];
                    *app.world_mut().get_mut::<Position>(one).unwrap() = Position::at_tile(at);
                }
                app.update();
                app.world_mut().get_mut::<Health>(one).unwrap().state = 1000.0;
                let now = app.world().resource::<crate::RunTime>().now(app.world().resource::<Time>());
                let mut foes = app.world_mut().query_filtered::<(&Heading, &Activating), With<crate::behaviour::Bar>>();
                let Some((&heading, left)) = foes.iter(app.world()).next().map(|(heading, winds)| (heading, winds.0.map(|blow| blow.left(now).as_secs_f32()))) else { continue };
                if let (Some((before, _)), Some(left)) = (was, left) {
                    if left > set {
                        turned += (before != heading) as u32;
                    } else if left < set - 2.0 * STEP.as_secs_f32() {
                        assert_eq!(before, heading, "{kind:?} turned with {left} to run");
                        held += 1;
                    }
                }
                was = left.map(|left| (heading, left));
            }
            assert!(turned > 3 && held > 50, "{kind:?} turned {turned} times as it wound up, and held its heading for {held} steps");
        }
    }

    fn strikes_its_cycle(kind: EnemyArchetype) {
        use AbilityType::Rush;
        let tuning = Tuning::DEFAULT;
        let began = stood_against(kind, 24.0, |_, _| 0);
        let struck: Vec<AbilityType> = began.iter().map(|&(blow, ..)| blow).collect();
        let cycle = kind.profile().cycle;
        assert!(struck.len() >= 2 * cycle.len(), "{kind:?}: {began:?}");
        assert!(struck.iter().enumerate().all(|(i, blow)| *blow == cycle[i % cycle.len()]), "{kind:?}: {struck:?}");
        for (i, &(blow, off, at)) in began.iter().enumerate() {
            match blow {
                Rush => assert!(off > 1, "it springs clear before it rushes: {off}"),
                _ => assert!((1..=tuning.blow(blow).unwrap().reach.round() as i32).contains(&off), "{blow:?} from {off} off"),
            }
            if let Some(&(.., next)) = began.get(i + 1) {
                let blow = tuning.blow(blow).unwrap();
                let least = common_bevy::systems::combat::damage::rests(&tuning, 1.0);
                assert!(next.since(at).as_secs_f32() >= blow.activation + blow.rest * least - 0.05);
            }
        }
    }
}
