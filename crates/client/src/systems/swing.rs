//! A player's swing: blows one behind the other (`AbilityType::SWING`), in
//! one clip to a class of weapon and one to a bare hand, which strikes
//! each and declares where it is held before the next. It is drawn over
//! whatever else the body is at, which `animator::update` goes on with: its
//! trunk and arms over a run as over a stand, and its legs only where the
//! body stands.
//!
//! The pose is a function of the clock alone, of when a blow began, when it
//! lands and how long the next may follow it, so a client that hears of one
//! late draws what every other does.

use std::{collections::{HashMap, HashSet}, time::Duration};

use bevy::{animation::AnimationTargetId, gltf::GltfNode, prelude::*};
use common::kit::Kind;
use common_bevy::{components::activation::Activation, message::AbilityType, moment::Moment};

use crate::systems::animator::Landing;

/// The joint a swing moves with everything it carries, whatever the legs are
/// at: the trunk's, over the hips.
const TRUNK: &str = "spine1";
/// The mask groups of an actor's graph: its [`TRUNK`] and what that carries,
/// and all the rest of it.
const UPPER: u32 = 0;
const LOWER: u32 = 1;
/// How long a swing takes to come in, and to give way to another or to
/// anything else done.
const BLEND: Duration = Duration::from_millis(120);
/// How long one held, and not gone on with, takes to give way to what the
/// body is at; and the legs, between the swing's and the body's own.
const SETTLE: Duration = Duration::from_millis(300);
/// The most of a joint a swing may take: its weight beside a body's one is
/// this against what is left, and all of it would be without end.
const MOST: f32 = 0.999;

/// The clip one swings in with a thing of the kind `held` in its main hand: a
/// fist's where that is no weapon, or nothing.
fn clip(held: Option<Kind>) -> &'static str {
    match held {
        Some(Kind::Sword) => "swing_sword",
        Some(Kind::Axe) => "swing_axe",
        Some(Kind::Mace) => "swing_mace",
        _ => "swing_fist",
    }
}

/// Where a blow comes in a swing; none for what is no blow of one.
fn place(ability: AbilityType) -> Option<usize> {
    AbilityType::SWING.iter().position(|&blow| blow == ability)
}

/// The nodes of one playing of a swing's clip: its trunk's and its legs'.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Nodes {
    upper: AnimationNodeIndex,
    lower: AnimationNodeIndex,
}

/// One swing as a body's file has it: its clip twice over, so
/// one may come in as the other goes, and what it declares of its blows.
#[derive(Debug)]
struct Combo {
    nodes: [Nodes; 2],
    blows: Vec<Landing>,
    seconds: f32,
}

/// The swings an actor's file has, by their clips' names, beside its other
/// clips on the entity with its `AnimationPlayer`.
#[derive(Component, Debug, Default)]
pub struct Combos(HashMap<&'static str, Combo>);

impl Combos {
    /// Adds to `graph` a node to each half of every swing `gltf` names, and
    /// tells which joints are of which half.
    pub fn from_gltf(gltf: &Gltf, nodes: &Assets<GltfNode>, graph: &mut AnimationGraph, declared: impl Fn(&str) -> Option<(Vec<Landing>, f32)>) -> Combos {
        let mut combos = HashMap::new();
        for name in [Some(Kind::Sword), Some(Kind::Axe), Some(Kind::Mace), None].map(clip) {
            let (Some(handle), Some((blows, seconds))) = (gltf.named_animations.get(name), declared(name)) else { continue };
            // A group masked is one the node leaves alone
            let nodes = std::array::from_fn(|_| Nodes {
                upper: graph.add_clip_with_mask(handle.clone(), 1 << LOWER, 1.0, graph.root),
                lower: graph.add_clip_with_mask(handle.clone(), 1 << UPPER, 1.0, graph.root),
            });
            combos.insert(name, Combo { nodes, blows, seconds });
        }
        if !combos.is_empty() {
            for (joint, group) in halves(gltf, nodes) {
                graph.add_target_to_mask_group(joint, group);
            }
        }
        Combos(combos)
    }
}

/// Every joint of `gltf`, named as an animation names it, by the path to it
/// from the root of its scene, and the mask group it is of.
fn halves(gltf: &Gltf, nodes: &Assets<GltfNode>) -> Vec<(AnimationTargetId, u32)> {
    fn walk(node: &GltfNode, path: &mut Vec<Name>, group: u32, nodes: &Assets<GltfNode>, out: &mut Vec<(AnimationTargetId, u32)>) {
        let group = if node.name == TRUNK { UPPER } else { group };
        path.push(Name::new(node.name.clone()));
        out.push((AnimationTargetId::from_names(path.iter()), group));
        for child in node.children.iter().filter_map(|child| nodes.get(child)) {
            walk(child, path, group, nodes, out);
        }
        path.pop();
    }
    let carried: HashSet<_> = gltf.nodes.iter().filter_map(|node| nodes.get(node)).flat_map(|node| node.children.iter().map(Handle::id)).collect();
    let mut out = Vec::new();
    for root in gltf.nodes.iter().filter(|node| !carried.contains(&node.id())).filter_map(|node| nodes.get(node)) {
        walk(root, &mut Vec::new(), LOWER, nodes, &mut out);
    }
    out
}

/// One blow of a swing under way: the clip from where it stood as the blow
/// began to its strike as it lands, on to where it is held, or to its end.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Blow {
    place: usize,
    from: f32,
    began: Moment,
    lands: Moment,
}

impl Blow {
    /// The seconds into the clip it stands at `now`.
    fn at(&self, combo: &Combo, now: Moment) -> f32 {
        let landing = combo.blows[self.place];
        if now < self.lands {
            let through = now.since(self.began).as_secs_f32() / self.lands.since(self.began).as_secs_f32();
            return self.from + (landing.strike - self.from) * through;
        }
        (landing.strike + now.since(self.lands).as_secs_f32()).min(landing.freeze.unwrap_or(combo.seconds))
    }

    /// When it gives way to what the body is at, gone on with by none: as the
    /// next may no longer follow, `chain` behind it, or, of the last, as its
    /// clip ends.
    fn lapses(&self, combo: &Combo, chain: Duration) -> Moment {
        let landing = combo.blows[self.place];
        self.lands + match landing.freeze {
            Some(_) => chain,
            None => Duration::from_secs_f32(combo.seconds - landing.strike).saturating_sub(SETTLE),
        }
    }
}

/// A swing as it is played: its blow, which of its clip's two playings it
/// has, when it came in, and when it was let go of and how fast, where it was.
#[derive(Clone, Copy, Debug)]
struct Playing {
    clip: &'static str,
    slot: usize,
    blow: Blow,
    came: Moment,
    let_go: Option<(Moment, Duration)>,
}

impl Playing {
    /// How much of the body it has at `now`, all of it 1, let go of or lapsed.
    fn share(&self, combo: &Combo, now: Moment, chain: Duration) -> f32 {
        let lapse = (self.blow.lapses(combo, chain), SETTLE);
        let (goes, takes) = self.let_go.filter(|&(at, _)| at < lapse.0).unwrap_or(lapse);
        let came = now.since(self.came).as_secs_f32() / BLEND.as_secs_f32();
        came.min(1.0) * (1.0 - now.since(goes).as_secs_f32() / takes.as_secs_f32()).max(0.0)
    }
}

/// Every swing under way of one actor, the last begun last, and how much of
/// its legs they have.
#[derive(Debug)]
pub struct Swings {
    /// The entity with the player they are played on, which outlives the
    /// actor's being able to swing.
    pub player: Entity,
    playing: Vec<Playing>,
    /// None before they are first laid
    legs: Option<f32>,
}

impl Swings {
    pub fn on(player: Entity) -> Swings {
        Swings { player, playing: Vec::new(), legs: None }
    }

    /// Begins `activation` with a thing of the kind `held`, where that is a
    /// blow of a swing `combos` has: from where the blow before it stands, if
    /// it goes on from that, and else over whatever was swung. Returns whether
    /// it was one.
    pub fn begin(&mut self, combos: &Combos, activation: &Activation, held: Option<Kind>, chain: Duration) -> bool {
        let Some(place) = place(activation.ability) else { return false };
        let clip = clip(held);
        let Some(combo) = combos.0.get(clip).filter(|combo| place < combo.blows.len()) else { return false };
        let (began, lands) = (activation.began, activation.ends());
        if let Some(last) = self.playing.last_mut() {
            let follows = last.clip == clip && last.blow.place + 1 == place && last.let_go.is_none() && began <= last.blow.lapses(combo, chain);
            if follows {
                last.blow = Blow { place, from: last.blow.at(combo, began), began, lands };
                return true;
            }
        }
        self.let_go(began);
        // Only two can play of one clip, and what is older has all but gone
        let slot = self.playing.last().filter(|last| last.clip == clip).map_or(0, |last| 1 - last.slot);
        self.playing.retain(|playing| playing.clip != clip || playing.slot != slot);
        let from = place.checked_sub(1).and_then(|before| combo.blows[before].freeze).unwrap_or(0.0);
        self.playing.push(Playing { clip, slot, blow: Blow { place, from, began, lands }, came: began, let_go: None });
        true
    }

    /// Lets go of whatever is swung at `now`: another swing begins, or
    /// something else is done.
    pub fn let_go(&mut self, now: Moment) {
        for playing in self.playing.iter_mut().filter(|playing| playing.let_go.is_none()) {
            playing.let_go = Some((now, BLEND));
        }
    }

    /// Lays the swings over what `player` plays, at `now`: `stands` where the
    /// body does and so steps as they do, `dt` since they last were. Returns
    /// whether any is left.
    pub fn lay(&mut self, combos: &Combos, player: &mut AnimationPlayer, now: Moment, chain: Duration, stands: bool, dt: Duration) -> bool {
        let step = dt.as_secs_f32() / SETTLE.as_secs_f32();
        let legs = match self.legs {
            None => f32::from(u8::from(stands)),
            Some(legs) if stands => (legs + step).min(1.0),
            Some(legs) => (legs - step).max(0.0),
        };
        self.legs = Some(legs);
        let mut shares = Vec::new();
        self.playing.retain(|playing| {
            let Some(combo) = combos.0.get(playing.clip) else { return false };
            let share = playing.share(combo, now, chain);
            let gone = share <= 0.0 && now > playing.came;
            if gone {
                stop(combo.nodes[playing.slot], player);
            } else {
                shares.push((combo.nodes[playing.slot], playing.blow.at(combo, now), share));
            }
            !gone
        });
        let upper = weights(shares.iter().map(|&(.., share)| share));
        let lower = weights(shares.iter().map(|&(.., share)| share * legs));
        for ((&(nodes, seconds, _), upper), lower) in shares.iter().zip(upper).zip(lower) {
            for (node, weight) in [(nodes.upper, upper), (nodes.lower, lower)] {
                player.play(node).set_speed(0.0).set_seek_time(seconds).set_weight(weight);
            }
        }
        !self.playing.is_empty()
    }

    /// Takes every swing off `player` at once.
    pub fn stop(&self, combos: &Combos, player: &mut AnimationPlayer) {
        for playing in &self.playing {
            if let Some(combo) = combos.0.get(playing.clip) {
                stop(combo.nodes[playing.slot], player);
            }
        }
    }
}

fn stop(nodes: Nodes, player: &mut AnimationPlayer) {
    player.stop(nodes.upper);
    player.stop(nodes.lower);
}

/// The weight that gives each of `shares` its share of a joint, each of what
/// the ones after it leave, beside a body whose own clips weigh one there
/// between them: a joint takes of each clip by its weight against the rest's.
fn weights(shares: impl DoubleEndedIterator<Item = f32>) -> Vec<f32> {
    let (mut left, mut has) = (1.0, Vec::new());
    for share in shares.rev() {
        let share = share.clamp(0.0, MOST);
        has.push(left * share);
        left *= 1.0 - share;
    }
    has.iter().rev().map(|share| share / left).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHAIN: Duration = Duration::from_millis(500);

    fn sword() -> Combos {
        let nodes = std::array::from_fn(|slot| Nodes { upper: AnimationNodeIndex::new(2 * slot + 1), lower: AnimationNodeIndex::new(2 * slot + 2) });
        let blows = vec![
            Landing { strike: 0.3, freeze: Some(0.5) },
            Landing { strike: 0.8, freeze: Some(1.0) },
            Landing { strike: 1.5, freeze: None },
        ];
        Combos(HashMap::from([("swing_sword", Combo { nodes, blows, seconds: 2.4 })]))
    }

    fn blow(ability: AbilityType, began: u64, length: u64) -> Activation {
        Activation { ability, target: None, began: Moment::from_millis(began), length: Duration::from_millis(length) }
    }

    fn swung(blows: &[Activation]) -> Swings {
        let (combos, mut swings) = (sword(), Swings::on(Entity::PLACEHOLDER));
        for activation in blows {
            assert!(swings.begin(&combos, activation, Some(Kind::Sword), CHAIN));
        }
        swings
    }

    /// Where the last begun stands in its clip, and its share, at `ms`.
    fn at(swings: &Swings, ms: u64) -> (f32, f32) {
        let (combos, now) = (sword(), Moment::from_millis(ms));
        let (last, combo) = (swings.playing.last().unwrap(), &combos.0["swing_sword"]);
        (last.blow.at(combo, now), last.share(combo, now, CHAIN))
    }

    /// The moment it strikes is the moment it lands, however long the blow is.
    #[test]
    fn a_blow_strikes_as_it_lands_and_is_held_behind_it() {
        for length in [200, 350, 900] {
            let swings = swung(&[blow(AbilityType::Cut, 1_000, length)]);
            assert!((at(&swings, 1_000 + length).0 - 0.3).abs() < 1e-4, "{length}");
            assert_eq!(at(&swings, 1_000 + length + 200).0, 0.5);
            assert_eq!(at(&swings, 1_000 + length + 450), (0.5, 1.0), "held for as long as the next may follow");
        }
    }

    #[test]
    fn one_not_gone_on_with_gives_way_once_the_next_may_not_follow() {
        let swings = swung(&[blow(AbilityType::Cut, 1_000, 350)]);
        assert_eq!(at(&swings, 1_350 + 500).1, 1.0);
        let half = at(&swings, 1_350 + 500 + 150);
        assert!(half.0 == 0.5 && (half.1 - 0.5).abs() < 1e-3, "{half:?}");
        assert_eq!(at(&swings, 1_350 + 500 + 300).1, 0.0);
    }

    /// Kept up, each begins as the last lands, before that is ever held.
    #[test]
    fn the_next_goes_on_from_where_the_last_stands() {
        let kept_up = [blow(AbilityType::Cut, 1_000, 350), blow(AbilityType::Backcut, 1_350, 350), blow(AbilityType::Cleave, 1_700, 600)];
        for n in 2..=3 {
            let (before, after) = (swung(&kept_up[..n - 1]), swung(&kept_up[..n]));
            let began = 1_350 + 350 * (n as u64 - 2);
            assert_eq!(after.playing.len(), 1, "one clip, gone on with");
            assert!((at(&before, began).0 - at(&after, began).0).abs() < 1e-4);
            assert!(at(&after, began + 50).0 > at(&after, began).0);
        }
        let held = swung(&[blow(AbilityType::Cut, 1_000, 350), blow(AbilityType::Backcut, 1_800, 350)]);
        assert_eq!(at(&held, 1_800), (0.5, 1.0), "from the hold, where it waited");
        assert!((at(&held, 2_150).0 - 0.8).abs() < 1e-4);
    }

    /// The first follows nothing: it comes in over what was swung, whose pose
    /// it does not share.
    #[test]
    fn one_begun_anew_comes_in_over_the_last_as_that_goes() {
        let swings = swung(&[blow(AbilityType::Cut, 1_000, 350), blow(AbilityType::Cut, 1_900, 350)]);
        let [old, new] = swings.playing[..] else { panic!("{swings:?}") };
        assert_ne!(old.slot, new.slot);
        let (combos, now) = (sword(), Moment::from_millis(1_960));
        let combo = &combos.0["swing_sword"];
        assert!(old.share(combo, now, CHAIN) < 1.0 && (new.share(combo, now, CHAIN) - 0.5).abs() < 1e-3);
        assert_eq!(old.blow.at(combo, now), 0.5, "it goes from where it was held");
    }

    #[test]
    fn what_is_no_weapon_is_a_fist_and_what_is_no_blow_of_a_swing_begins_none() {
        assert_eq!(clip(Some(Kind::Map)), clip(None));
        let each: HashSet<_> = [Some(Kind::Sword), Some(Kind::Axe), Some(Kind::Mace), None].map(clip).into();
        assert_eq!(each.len(), 4);
        let (combos, mut swings) = (sword(), Swings::on(Entity::PLACEHOLDER));
        assert!(!swings.begin(&combos, &blow(AbilityType::Cut, 0, 350), None, CHAIN), "a body whose file has no such clip");
        assert!(!swings.begin(&combos, &blow(AbilityType::Parry, 0, 800), Some(Kind::Sword), CHAIN));
        assert!(swings.playing.is_empty());
    }

    /// The player's own file, played by the engine: a joint of the trunk is
    /// where the swing alone has it, whatever the legs are at, and a leg where
    /// the run alone has it, until the body stands.
    #[test]
    fn a_swing_takes_the_trunk_and_leaves_the_legs_their_run() {
        use bevy::animation::{AnimatedBy, AnimationPlugin};
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin { file_path: crate::ASSETS.to_string_lossy().into_owned(), ..default() },
            AnimationPlugin,
        ));
        app.init_asset::<WorldAsset>().init_asset::<Mesh>().init_asset::<Image>().init_asset::<StandardMaterial>().init_asset::<bevy::mesh::skinning::SkinnedMeshInverseBindposes>();
        app.add_plugins(bevy::gltf::GltfPlugin::default());
        app.finish();
        app.cleanup();
        let file: Handle<Gltf> = app.world().resource::<AssetServer>().load("actors/player-basic.glb");
        for _ in 0..2_000 {
            app.update();
            if app.world().resource::<AssetServer>().is_loaded_with_dependencies(&file) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let world = app.world_mut();
        let gltf = world.resource::<Assets<Gltf>>().get(&file).expect("the player's file loads");
        let nodes = world.resource::<Assets<GltfNode>>();
        let (graph, clips, combos) = crate::systems::animator::Clips::from_gltf(gltf, nodes);
        let joints = halves(gltf, nodes);
        let (upper, lower): (Vec<_>, Vec<_>) = joints.iter().copied().partition(|&(_, group)| group == UPPER);
        assert!(upper.len() > 10 && lower.len() > 5, "{} and {}", upper.len(), lower.len());
        let graph = AnimationGraphHandle(world.resource_mut::<Assets<AnimationGraph>>().add(graph));

        // One body to each way of playing, every joint of it an entity
        let run = clips.node(crate::systems::animator::Clip::Run).unwrap();
        let played = |app: &mut App, run_at: Option<f32>, swings: Option<bool>| {
            let world = app.world_mut();
            let body = world.spawn((AnimationPlayer::default(), graph.clone())).id();
            let bones: Vec<_> = joints.iter().map(|&(joint, _)| world.spawn((joint, AnimatedBy(body), Transform::default())).id()).collect();
            let mut player = world.get_mut::<AnimationPlayer>(body).unwrap();
            if let Some(at) = run_at {
                player.play(run).set_speed(0.0).set_seek_time(at);
            }
            if let Some(stands) = swings {
                let mut swung = Swings::on(body);
                let activation = blow(AbilityType::Cut, 1_000, 350);
                assert!(swung.begin(&combos, &activation, Some(Kind::Sword), CHAIN), "the player's file has a sword's swing");
                swung.lay(&combos, &mut player, activation.ends() + Duration::from_millis(200), CHAIN, stands, Duration::ZERO);
            }
            for _ in 0..3 {
                app.update();
            }
            bones.into_iter().map(|bone| *app.world().get::<Transform>(bone).unwrap()).collect::<Vec<_>>()
        };
        let runs = played(&mut app, Some(0.2), None);
        let swung = played(&mut app, None, Some(true));
        let both = played(&mut app, Some(0.2), Some(false));
        let stood = played(&mut app, Some(0.2), Some(true));
        let apart = |a: &Transform, b: &Transform| a.rotation.angle_between(b.rotation) + a.translation.distance(b.translation);
        let (mut told, mut strayed) = (0, Vec::new());
        for (k, &(_, group)) in joints.iter().enumerate() {
            let of = if group == UPPER { &swung } else { &runs };
            told += usize::from(apart(&runs[k], &swung[k]) > 0.1);
            if apart(&both[k], &of[k]) > 0.02 || apart(&stood[k], &swung[k]) > 0.02 {
                strayed.push((k, group, apart(&both[k], &of[k]), apart(&stood[k], &swung[k])));
            }
        }
        assert!(told > 8, "the run and the swing are told apart by {told} joints");
        assert_eq!(strayed, vec![]);
    }

    /// A weapon with no clip of its own is swung as a fist is, and a body
    /// without the clip stands still as it strikes, and nothing says so: every
    /// people has one for every weapon there is and for none, a blow of it to
    /// each of the game's, in order, and a hold between.
    #[test]
    fn every_people_swings_every_weapon_and_its_fists() {
        for people in common::look::PEOPLES {
            let file = crate::systems::animator::file_of(people.body);
            let weapons = common::kit::SETS.iter().map(|set| set.kind).filter(|kind| kind.is_weapon());
            for held in weapons.map(Some).chain([None]) {
                let name = clip(held);
                assert!(held.is_none() || name != clip(None), "a {held:?} is swung as a fist is");
                let blows = file["nodes"].as_array().unwrap().iter().find_map(|node| node.pointer(&format!("/extras/animgen/{name}/blows")))
                    .unwrap_or_else(|| panic!("{} has no {name}", people.body));
                let blows: Vec<Landing> = serde_json::from_value(blows.clone()).unwrap();
                assert_eq!(blows.len(), AbilityType::SWING.len(), "{} {name}", people.body);
                let moments: Vec<f32> = blows.iter().flat_map(|blow| [Some(blow.strike), blow.freeze]).flatten().collect();
                assert!(moments.windows(2).all(|pair| pair[0] < pair[1]), "{} {name}: {moments:?}", people.body);
                assert!(blows.split_last().is_some_and(|(last, held)| last.freeze.is_none() && held.iter().all(|blow| blow.freeze.is_some())));
            }
        }
    }

    /// The engine takes of each clip by its weight against the sum of them.
    #[test]
    fn a_weight_gives_the_share_it_was_made_for() {
        let of = |shares: &[f32]| {
            let weights = weights(shares.iter().copied());
            let all = 1.0 + weights.iter().sum::<f32>();
            weights.into_iter().map(|weight| weight / all).collect::<Vec<_>>()
        };
        assert!((of(&[0.25])[0] - 0.25).abs() < 1e-4);
        assert!(of(&[1.0])[0] > 0.99);
        let two = of(&[0.5, 0.5]);
        assert!((two[1] - 0.5).abs() < 1e-4 && (two[0] - 0.25).abs() < 1e-4, "the later over the earlier: {two:?}");
        assert_eq!(of(&[0.0]), [0.0]);
    }
}
