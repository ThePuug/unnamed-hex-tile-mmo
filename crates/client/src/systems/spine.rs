//! A body longer than a tile, as it lies: from its position back over the
//! tiles its front has come over (`Behind`), through the middle of each edge
//! it crossed and round in between, every joint of its back and its tail on
//! that line and as high over the ground under it as it rests. The faces it
//! clings to (`movement::clings`) are ground of its line as any is, stood on
//! edge ([`rock`]), and it goes over them as round as its joints let it, off
//! the rock by its own height ([`Curve`]). From its withers on, its neck and
//! its head go the way the actor faces, over the ground there, so it looks
//! about with its feet where they are. Each joint turns and leans no further
//! than the rig says. A clip is played as it is made, on a straight body, and
//! all of this is laid over it.
//!
//! The line is made of the tiles alone, so whoever sees the body has it lie
//! the same, however late they met it.

use std::collections::{HashMap, HashSet};

use bevy::{gltf::GltfNode, prelude::*};

use common::body::NOSE;
use common_bevy::{
    components::{behind::{is_long, Behind}, entity_type::{actor::ActorIdentity, EntityType}, position::VisualPosition, status::Status, Air, AirTime, Loc},
    path::stands_on,
    resources::map::Map,
    systems::movement::{clung_y_from, is_face, short_way, Climb},
};
use qrz::Qrz;

use crate::{resources::RenderOrigin, systems::{actor::actor_name, animator::Rig, equipment::{rig, Worn}}};

/// The most tiles its front is drawn behind its `Loc`: what it runs over in the
/// server's tick, and the corner of another.
const LATE: usize = 2;

/// How far a bone turns, in radians, and how far the body goes, for each unit
/// its front goes: past what the curve it lies on asks of it, so it is on that
/// wherever its front goes and however fast. What the curve itself comes to be
/// at once, as a hollow it lay across is one it goes down into, it goes over
/// to no faster than that and [`COMES`].
const GOES: [f32; 2] = [2.5, 1.5];

/// How far a bone turns and how far the body goes in a second beside.
const COMES: [f32; 2] = [4.0, 3.0];

/// The furthest it is carried in a frame that it is drawn over: any further it
/// is put there, the render's origin moved with it.
const CARRIED: f32 = 4.0;

/// Points the line has to a tile: near enough that a joint between two is
/// on the round of it.
const ROUND: usize = 6;

/// How far apart the points of the ground it lies over are read, and those of
/// the curve it lies along.
const FINE: f32 = 0.15;

/// The length of itself it takes to come round a corner of the rock: joints
/// so far apart that turn no more than the salamander's come round no sharper.
const BENDS: f32 = 2.4;

/// How long a stretch along the ground counts for as much in the way a bone
/// lies as the way its line goes there: less, and it is going up or down.
const UPRIGHT: f32 = 0.05;

/// The joint its neck goes on from its back by.
const WITHERS: &str = "spine2";

/// How far a joint leans either way whose file says only how far it turns,
/// in degrees.
const UNSAID: f32 = 20.0;

/// What a body's file says of its rig, on its root, in degrees: how far each
/// joint to the head turns to a side, and how far each of the back and the
/// tail bends, to a side, down and up, by where the end of its bone further
/// from the hips goes.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Declared {
    turns: HashMap<String, f32>,
    bends: HashMap<String, [f32; 3]>,
}

/// One bone along the body.
#[derive(Clone, Debug)]
struct Bone {
    joint: Entity,
    /// Where its joint rests, from the rig's root, at the size it stands
    rest: Vec3,
    /// How far it turns off the one it hangs from, to either side, and how
    /// far its front leans down and up, in radians
    turns: f32,
    leans: [f32; 2],
    /// Its bearing, to the left of north, and how far its front is up
    lies: Vec2,
    /// Its joint as its clip had it, while this is laid over that
    clip: Option<Quat>,
}

/// The back and the tail of a body longer than a tile, on the entity its
/// scene hangs from.
#[derive(Component)]
pub struct Spine {
    /// The rig's root, and where it rests
    root: Entity,
    rest: Transform,
    /// From the hips to the head, the hips first, each hung from the last
    back: Vec<Bone>,
    /// From the hips to the tip of the tail, each hung from the last and the
    /// first from the hips
    tail: Vec<Bone>,
    /// The bone of the back it looks about from, held where its body lies
    withers: usize,
    /// Where the actor's position is at rest, and where the body ends, from
    /// the rig's root
    front: Vec3,
    end: Vec3,
    /// Where the joint of its withers is, from the actor
    held: Vec3,
    /// Where the actor stood and which way it faced as it was last laid
    stood: Option<Vec3>,
    facing: f32,
}

/// Finds the bones of each body longer than a tile once its scene is in the
/// world.
#[allow(clippy::type_complexity)]
pub fn find(
    mut commands: Commands,
    bodies: Query<(Entity, &Rig, &EntityType), (With<Children>, With<VisualPosition>, Without<Spine>)>,
    worn: Query<Entity, With<Worn>>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
    gltfs: Res<Assets<Gltf>>,
    nodes: Res<Assets<GltfNode>>,
) {
    for (body, file, &typ) in &bodies {
        let stem = actor_name(typ);
        let Some(frame) = common::body::frame(stem).filter(|frame| is_long(frame.rear)) else { continue };
        let pieces: HashSet<Entity> = worn.iter().collect();
        let Some(root) = rig(body, stem, &children, &parents, &names, &pieces) else { continue };
        let named = |e: Entity| names.get(e).map(|name| name.as_str()).unwrap_or_default();
        let joint = |of: &str| children.iter_descendants(root).find(|&e| named(e) == of);
        let (Some(hips), Some(head), Some(gltf)) = (joint("pelvis"), joint("head"), gltfs.get(&file.0)) else { continue };
        let node = |of: &str| gltf.named_nodes.get(of).and_then(|node| nodes.get(node));
        let Some(rest) = node(stem).map(|node| node.transform) else { continue };
        let said: Declared = node(stem).and_then(|node| serde_json::from_str(&node.extras.as_ref()?.value).ok()).unwrap_or_default();

        let bone = |joint: Entity| {
            let name = named(joint);
            let rest = rest.scale * std::iter::once(joint).chain(parents.iter_ancestors(joint).take_while(|&e| e != root))
                .filter_map(|e| node(named(e)))
                .fold(Vec3::ZERO, |at, node| node.transform.transform_point(at));
            let [turns, down, up] = said.bends.get(name).copied().unwrap_or([said.turns.get(name).copied().unwrap_or_default(), UNSAID, UNSAID]).map(f32::to_radians);
            // A tail's far end is its back one, and its front is up as that is down
            let leans = if name.starts_with("tail") { [up, down] } else { [down, up] };
            Bone { joint, rest, turns, leans, lies: Vec2::ZERO, clip: None }
        };
        let mut back: Vec<Bone> = std::iter::once(head).chain(parents.iter_ancestors(head).take_while(|&e| e != hips)).chain([hips]).map(bone).collect();
        back.reverse();
        let tail: Vec<Bone> = std::iter::successors(joint("tail"), |&last| {
            children.get(last).ok()?.iter().find(|&e| named(e).starts_with("tail."))
        }).map(bone).collect();
        let withers = back.iter().position(|bone| named(bone.joint) == WITHERS).unwrap_or(back.len() - 1);
        let front = Vec3::Z * (NOSE - frame.reach);
        commands.entity(body).insert(Spine { root, rest, back, tail, withers, front, end: front + Vec3::Z * frame.rear, held: Vec3::ZERO, stood: None, facing: 0.0 });
    }
}

/// Puts each joint back as its clip had it, before the clip goes on.
pub fn unlay(mut spines: Query<&mut Spine>, mut transforms: Query<&mut Transform>) {
    for mut spine in &mut spines {
        let Spine { back, tail, .. } = &mut *spine;
        for bone in back.iter_mut().chain(tail) {
            if let (Some(clip), Ok(mut joint)) = (bone.clip.take(), transforms.get_mut(bone.joint)) {
                joint.rotation = clip;
            }
        }
    }
}

/// Lays each body along the tiles it is on.
#[allow(clippy::type_complexity)]
pub fn lay(
    mut spines: Query<(Entity, &mut Spine, &Behind, &Loc, Option<&EntityType>, Option<&Status>, Option<&AirTime>)>,
    mut transforms: Query<&mut Transform>,
    parents: Query<&ChildOf>,
    map: Res<Map>,
    origin: Res<RenderOrigin>,
    time: Res<Time>,
) {
    for (ent, mut spine, behind, &loc, typ, status, air) in &mut spines {
        let Ok(&actor) = transforms.get(ent) else { continue };
        let draft = ActorIdentity::draft_of(typ, status);
        let climb = Climb::BOUND.by(ActorIdentity::frame_of(typ, status).as_ref(), 0.0);
        // What is drawn comes to its `Loc` over the server's tick after it is
        // told of, and may be on one it has left since, or ahead of it
        let on: Qrz = origin.tile_at(&map, actor.translation);
        let mut behind = behind.clone();
        let left = behind.left().iter().take(LATE).position(|tile| tile.flat_distance(&on) == 0);
        let back: Vec<Loc> = behind.left().iter().copied().take(left.map_or(0, |left| left + 1)).collect();
        for tile in back {
            behind.follow(tile, &map);
        }
        if left.is_none() && on.flat_distance(&loc) == 1 {
            behind.follow(Loc::new(on), &map);
        }
        let at = if left.is_some() || on.flat_distance(&loc) <= 1 { on } else { *loc };
        // Over a gap it is stretched across it lies at the level it went over
        // that at, as over ground
        let over = air.filter(|air| matches!(air.step, Air::Striding { over: true, .. })).map(|_| at);
        let across: Vec<Qrz> = over.into_iter().chain(behind.left().iter().map(|tile| **tile).filter(|&tile| !stands_on(&map, tile - Qrz::Z))).collect();
        let ground = |at: Vec2, near: f32| {
            let on = origin.tile_at(&map, Vec3::new(at.x, near, at.y));
            if let Some(&tile) = across.iter().find(|tile| tile.flat_distance(&on) == 0) {
                return Some((tile - Qrz::Z, origin.render_tile(&map, tile).y));
            }
            let floor = map.stood(on)?;
            Some((floor, clung_y_from(origin.tile(), at, floor, draft, &map)))
        };
        let face = |from: Qrz, to: Qrz| is_face(from, to, draft, &map).then(|| climb.takes(&map, from, to));
        let tiles: Vec<Vec2> = std::iter::once(at).chain(behind.left().iter().map(|tile| **tile)).map(|tile| origin.render_tile(&map, tile).xz()).collect();
        let line = line(actor.translation.xz(), &tiles);

        let facing = actor.rotation.to_euler(EulerRot::YXZ).0;
        let curve = Curve::over(&line, actor.translation, facing, spine.behind(spine.end), spine.lift(), ground, face);
        spine.pose(&curve, actor.translation, facing, time.delta_secs());

        let (hips, at) = spine.stands();
        let Spine { root, rest, back, tail, facing, .. } = &mut *spine;
        if let Ok(mut root) = transforms.get_mut(*root) {
            root.set_if_neq(Transform { translation: at + hips * rest.translation, rotation: hips * rest.rotation, ..*rest });
        }
        // The hips are laid by the root; each other bone by what it lies off
        // the one it hangs from
        let from = hips * rest.rotation;
        let facing = *facing;
        let within = |lies: Vec2| from.inverse() * laid(lies, facing) * rest.rotation;
        for chain in [&mut back[..], &mut tail[..]] {
            let mut last = Quat::IDENTITY;
            for bone in chain {
                let lies = within(bone.lies);
                let turn = lies * last.inverse();
                last = lies;
                let above = parents.iter_ancestors(bone.joint).take_while(|&e| e != *root)
                    .filter_map(|e| transforms.get(e).ok())
                    .fold(Quat::IDENTITY, |below, above| above.rotation * below);
                let Ok(mut joint) = transforms.get_mut(bone.joint) else { continue };
                bone.clip = Some(joint.rotation);
                joint.rotation = (above.inverse() * turn * above * joint.rotation).normalize();
            }
        }
    }
}

/// How a bone that lies as `lies` ([`Bone::lies`]) is turned off the way
/// `facing` goes.
fn laid(lies: Vec2, facing: f32) -> Quat {
    Quat::from_rotation_y(lies.x - facing) * Quat::from_rotation_x(lies.y)
}

/// The line a body lies along from `front` back, over tiles by their
/// middles, the front's first: round each from edge to edge, by the middles
/// of the edges it crossed, and on straight past the last. In the front's
/// own it comes round only as that turns off the way it came in, and it goes
/// over that edge where the front did until that is well in, so the line is
/// the same as it leaves a tile and as it is in the next.
fn line(front: Vec2, tiles: &[Vec2]) -> Vec<Vec2> {
    let mut line = vec![front];
    for (k, pair) in tiles.windows(2).enumerate() {
        let mut edge = (pair[0] + pair[1]) / 2.0;
        let from = *line.last().unwrap();
        let mut over = pair[0];
        if k == 0 {
            let (half, way) = (pair[0].distance(edge), (pair[0] - edge).normalize_or_zero());
            let (off, within) = (front - edge, (front - edge).dot(way).clamp(0.0, half));
            edge += (off - way * off.dot(way)) * (1.0 - within / half.max(1e-6));
            over = edge + way * within;
        }
        line.extend((1..=ROUND).map(|n| {
            let t = n as f32 / ROUND as f32;
            from.lerp(over, t).lerp(over.lerp(edge, t), t)
        }));
    }
    if let [.., before, last] = line[..] {
        line.push(last + (last - before).normalize_or_zero() * 100.0);
    }
    line
}

/// The ground along `way`, a place for how far along it is, from one whose
/// feet are at `feet` out to `far`: stretches of it, each its points by how
/// far along and how high, a face between every two. `ground` is the floor
/// under a place and its height, near another, and `face` whether the step
/// between two floors is a face and one it takes: past one it does not, or
/// past the ground there is, it goes on level.
fn rock(way: impl Fn(f32) -> Vec2, feet: f32, far: f32, ground: &impl Fn(Vec2, f32) -> Option<(Qrz, f32)>, face: &impl Fn(Qrz, Qrz) -> Option<bool>) -> Vec<Vec<Vec2>> {
    let Some((mut on, high)) = ground(way(0.0), feet) else { return vec![vec![Vec2::new(0.0, feet), Vec2::new(far, feet)]] };
    let mut rock = vec![vec![Vec2::new(0.0, high)]];
    let mut last = Vec2::new(0.0, high);
    while last.x < far {
        let mut next = last.x + FINE;
        let Some((mut tile, mut high)) = ground(way(next), last.y) else { break };
        if let Some(takes) = (tile != on).then(|| face(on, tile)).flatten() {
            if !takes {
                break;
            }
            let mut before = last.x;
            for _ in 0..6 {
                let middle = (before + next) / 2.0;
                match ground(way(middle), last.y) {
                    Some((there, y)) if there != on => (next, tile, high) = (middle, there, y),
                    Some((_, y)) => (before, last.y) = (middle, y),
                    None => break,
                }
            }
            rock.last_mut().unwrap().push(Vec2::new(next, last.y));
            rock.push(Vec::new());
        }
        (on, last) = (tile, Vec2::new(next, high));
        rock.last_mut().unwrap().push(last);
    }
    rock.last_mut().unwrap().push(Vec2::new(far.max(last.x + FINE), last.y));
    rock
}

/// How high a stretch of ground is at `at` along it, and past either end as
/// high as there.
fn high(stretch: &[Vec2], at: f32) -> f32 {
    let k = stretch.partition_point(|point| point.x <= at);
    match (k.checked_sub(1).map(|k| stretch[k]), stretch.get(k)) {
        (Some(before), Some(after)) => before.y + (after.y - before.y) * (at - before.x) / (after.x - before.x).max(1e-6),
        (Some(end), None) => end.y,
        (None, _) => stretch[0].y,
    }
}

/// How far each point of a line of ground is along it, up and down its faces
/// too.
fn gone(line: &[Vec2]) -> Vec<f32> {
    let mut gone = 0.0;
    std::iter::once(0.0).chain(line.windows(2).map(|pair| {
        gone += if pair[1].x > pair[0].x { pair[1].x - pair[0].x } else { (pair[1].y - pair[0].y).abs() };
        gone
    })).collect()
}

/// The curve a body's joints lie on, from past its nose to past its end, as
/// they would each at the height of its withers: the ground under it, each
/// face stood off on its lower side by that height, raised by it and brought
/// round by [`BENDS`].
struct Curve {
    /// Its points, from ahead back, [`FINE`] apart along the ground
    points: Vec<Vec3>,
    /// The one its position is at
    front: usize,
    /// The way its line goes at each, ahead
    ways: Vec<Vec2>,
}

impl Curve {
    /// That of a body whose position is at `actor`, on a face where it is on
    /// one, facing `facing`, that ends `length` behind it along `line` and
    /// carries its joints at `lift`; `ground` and `face` as [`rock`] has them.
    #[allow(clippy::too_many_arguments)]
    fn over(line: &[Vec2], actor: Vec3, facing: f32, length: f32, lift: f32, ground: impl Fn(Vec2, f32) -> Option<(Qrz, f32)>, face: impl Fn(Qrz, Qrz) -> Option<bool>) -> Curve {
        let ahead = (Quat::from_rotation_y(facing) * Vec3::NEG_Z).xz();
        let mut gones = 0.0;
        let gones: Vec<f32> = std::iter::once(0.0).chain(line.windows(2).map(|pair| { gones += pair[0].distance(pair[1]); gones })).collect();
        let way = |back: f32| {
            if back <= 0.0 {
                return actor.xz() - ahead * back;
            }
            let k = gones.partition_point(|&gone| gone <= back).clamp(1, line.len() - 1);
            line[k - 1].lerp(line[k], (back - gones[k - 1]) / (gones[k] - gones[k - 1]).max(1e-6))
        };

        // The ground from ahead of it to behind it, one stretch where it is
        let room = BENDS + 2.0 * lift;
        let mut stretches = rock(|far| way(-far), actor.y, NOSE + room, &ground, &face);
        for stretch in &mut stretches {
            stretch.reverse();
            stretch.iter_mut().for_each(|point| point.x = -point.x);
        }
        stretches.reverse();
        // However it came to lie so, what is behind it is what it lies on
        let mut behind = rock(way, actor.y, length + room, &ground, &|from, to| face(from, to).map(|_| true)).into_iter();
        stretches.last_mut().unwrap().extend(behind.next().unwrap().into_iter().skip(1));
        stretches.extend(behind);

        // A hollow a tile wide is too narrow for it to come round in, down and
        // up: it only reaches down into one, and lies across any its front is
        // not in. What is between one stretch and the next is that or a face
        let narrow = |stretches: &[Vec<Vec2>], k: usize| {
            let (first, last) = (stretches[k][0], *stretches[k].last().unwrap());
            let (before, after) = (stretches[k - 1].last().unwrap().y, stretches[k + 1][0].y);
            last.x - first.x < BENDS + lift && first.y < before && last.y < after
        };
        let within = |stretch: &[Vec2]| stretch[0].x <= 0.0 && 0.0 <= stretch[stretch.len() - 1].x;
        let mut between: Vec<Vec<Vec2>> = stretches.windows(2).map(|pair| vec![*pair[0].last().unwrap(), pair[1][0]]).collect();
        while let Some(k) = (1..stretches.len().saturating_sub(1)).find(|&k| !within(&stretches[k]) && narrow(&stretches, k)) {
            let hollow = stretches.remove(k);
            let far = between.remove(k);
            between[k - 1].extend(hollow.into_iter().skip(1).chain(far.into_iter().skip(1)));
        }

        // The same ground with each face on its lower side by its height, and
        // where along each of the two what is the same place of both is
        let whole: Vec<Vec2> = stretches.iter().zip(between.iter().map(|path| &path[..]).chain([&[][..]]))
            .flat_map(|(stretch, path)| stretch.iter().chain(path.iter().skip(1).take(path.len().saturating_sub(2)))).copied().collect();
        let mut faces: Vec<f32> = between.iter().map(|path| {
            let (from, to) = (path[0], path[path.len() - 1]);
            if from.y > to.y { from.x + lift } else { to.x - lift }
        }).collect();
        for k in 1..faces.len() {
            faces[k] = faces[k].max(faces[k - 1]);
        }
        let (start, end) = (whole[0].x, whole[whole.len() - 1].x);
        let mut off: Vec<Vec2> = Vec::new();
        for (k, stretch) in stretches.iter().enumerate() {
            let from = if k > 0 { faces[k - 1] } else { start };
            let to = faces.get(k).copied().unwrap_or(end).max(from);
            off.push(Vec2::new(from, high(stretch, from)));
            off.extend(stretch.iter().filter(|point| from < point.x && point.x < to));
            off.push(Vec2::new(to, high(stretch, to)));
        }
        let (on_whole, on_off) = (gone(&whole), gone(&off));
        let place = |line: &[Vec2], gone: &[f32], at: f32, before: bool| {
            let k = if before { line.partition_point(|point| point.x < at) } else { line.partition_point(|point| point.x <= at).max(1) - 1 };
            let k = k.min(line.len() - 1);
            gone[k] + (at - line[k].x)
        };
        let mut same = vec![(0.0, 0.0)];
        for (path, &stands) in between.iter().zip(&faces) {
            let (from, to) = (path[0].x.min(stands), path[path.len() - 1].x.max(stands));
            for (at, before) in [(from, true), (to, false)] {
                let next = (place(&whole, &on_whole, at, before), place(&off, &on_off, at, before));
                let last = *same.last().unwrap();
                if next.0 > last.0 && next.1 > last.1 { same.push(next); }
            }
        }
        same.push((on_whole[whole.len() - 1], on_off[off.len() - 1]));

        // Where its position is on the ground, and so on that
        let feet = Vec2::new(0.0, actor.y);
        let stood = whole.windows(2).zip(on_whole.windows(2)).map(|(pair, gone)| {
            let way = pair[1] - pair[0];
            let t = ((feet - pair[0]).dot(way) / way.length_squared().max(1e-9)).clamp(0.0, 1.0);
            ((pair[0] + way * t).distance_squared(feet), gone[0] + (gone[1] - gone[0]) * t)
        }).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |(_, gone)| gone);
        let k = same.partition_point(|pair| pair.0 <= stood).clamp(1, same.len() - 1);
        let (a, b) = (same[k - 1], same[k]);
        let stood = a.1 + (b.1 - a.1) * (stood - a.0) / (b.0 - a.0).max(1e-6);

        // Each of its points the middle of the ground about it
        let read = |at: f32| {
            let k = on_off.partition_point(|&gone| gone <= at).clamp(1, off.len() - 1);
            off[k - 1].lerp(off[k], ((at - on_off[k - 1]) / (on_off[k] - on_off[k - 1]).max(1e-6)).clamp(0.0, 1.0))
        };
        let about = (BENDS / 2.0 / FINE).round() as i32;
        let front = ((NOSE + BENDS / 2.0) / FINE).ceil() as i32;
        let last = ((length + BENDS / 2.0) / FINE).ceil() as i32 + front;
        let ground: Vec<Vec2> = (-about..=last + about).map(|k| read(stood + (k - front) as f32 * FINE)).collect();
        let curve: Vec<Vec2> = ground.windows(2 * about as usize + 1).map(|about| about.iter().sum::<Vec2>() / about.len() as f32).collect();
        Curve {
            points: curve.iter().map(|point| { let at = way(point.x); Vec3::new(at.x, point.y + lift, at.y) }).collect(),
            ways: curve.iter().map(|point| (way(point.x - FINE) - way(point.x + FINE)).normalize_or_zero()).collect(),
            front: front as usize,
        }
    }

    /// The first place from the point at `at` on, by `by` of them at a time,
    /// that is `apart` from `from`, and the point it is next to.
    fn along(&self, mut at: usize, by: isize, from: Vec3, apart: f32) -> (Vec3, usize) {
        while let Some(next) = at.checked_add_signed(by).filter(|&next| next < self.points.len()) {
            if self.points[next].distance(from) >= apart {
                // Where the stretch leaves the ball about `from`
                let (way, off) = (self.points[next] - self.points[at], self.points[at] - from);
                let (a, b, c) = (way.length_squared(), off.dot(way), off.length_squared() - apart * apart);
                let t = (-b + (b * b - a * c).max(0.0).sqrt()) / a.max(1e-9);
                return (self.points[at] + way * t.clamp(0.0, 1.0), at);
            }
            at = next;
        }
        (self.points[at], at)
    }
}

impl Spine {
    /// How far behind the actor's position what rests at `rest` is.
    fn behind(&self, rest: Vec3) -> f32 {
        rest.z - self.front.z
    }

    /// How high its joints are carried, by its withers'.
    fn lift(&self) -> f32 {
        self.back[self.withers].rest.y
    }

    /// Lays each bone where `curve` has it, from the actor's position,
    /// `actor`; from its withers on, the way it faces, `facing`, up or down as
    /// the ground ahead goes. `secs` after it was last laid it comes no further
    /// from there than it goes ([`GOES`], [`COMES`]).
    fn pose(&mut self, curve: &Curve, actor: Vec3, facing: f32, secs: f32) {
        let gone = self.stood.map(|stood| actor.distance(stood)).filter(|&gone| gone < CARRIED);
        let [turns, goes] = [0, 1].map(|k| gone.map_or(f32::INFINITY, |gone| GOES[k] * gone + COMES[k] * secs));
        let was = self.stood.map_or(Vec3::ZERO, |stood| stood + self.held);
        (self.stood, self.facing) = (Some(actor), facing);
        // Every joint behind its position, nearest first, and the body's end
        let behind = |rest: Vec3| rest.z - self.front.z;
        let mut stops: Vec<f32> = self.back[..=self.withers].iter().rev().chain(&self.tail).map(|bone| behind(bone.rest)).filter(|&stop| stop > 0.0).collect();
        stops.push(behind(self.end));
        // A tail's first joint may rest beside the hips'
        stops.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        let (mut at, mut on, mut gone) = (curve.points[curve.front], curve.front, 0.0);
        let (nose, past) = curve.along(on, -1, at, NOSE);
        let mut points = vec![(-NOSE, nose, past), (0.0, at, on)];
        for stop in stops {
            (at, on) = curve.along(on, 1, at, stop - gone);
            gone = stop;
            points.push((stop, at, on));
        }
        // How the body lies over the stretch of itself about `middle`: up a
        // face, where that is no way along the ground, the way its line goes
        let lies = |middle: f32| {
            let k = points.windows(2).position(|pair| middle < pair[1].0).unwrap_or(points.len() - 2);
            let way = points[k].1 - points[k + 1].1;
            let along = way.xz() + curve.ways[(points[k].2 + points[k + 1].2) / 2] * UPRIGHT;
            Vec2::new((-along.x).atan2(-along.y), way.y.atan2(way.xz().length()))
        };

        let withers = points[2].1;
        self.held = if goes.is_finite() { was + (withers - was).clamp_length_max(goes) } else { withers } - actor;
        let mut last = Vec2::ZERO;
        for k in 0..self.back.len() {
            // It carries the body from its joint to the next ahead
            let ends = self.back.get(k + 1).map_or(-NOSE, |next| behind(next.rest));
            let wanted = lies((behind(self.back[k].rest) + ends) / 2.0);
            let wanted = if k < self.withers { wanted } else { Vec2::new(facing, wanted.y) };
            last = self.back[k].come(wanted, (k > 0).then_some(last), turns);
        }
        let mut last = self.back[0].lies;
        for k in 0..self.tail.len() {
            let ends = self.tail.get(k + 1).map_or(behind(self.end), |next| behind(next.rest));
            let wanted = lies((behind(self.tail[k].rest) + ends) / 2.0);
            last = self.tail[k].come(wanted, Some(last), turns);
        }
    }

    /// How its hips are turned, and where the rig's root stands from the
    /// actor for its withers to be where they are held.
    fn stands(&self) -> (Quat, Vec3) {
        let hips = laid(self.back[0].lies, self.facing);
        let at = self.back[..=self.withers].windows(2)
            .fold(hips * self.back[0].rest, |at, pair| at + laid(pair[0].lies, self.facing) * (pair[1].rest - pair[0].rest));
        (hips, Quat::from_rotation_y(-self.facing) * self.held - at)
    }
}

impl Bone {
    /// Comes to lie as `wanted`, each way by no more than `most`, and no
    /// further off the one it hangs from, which lies `last`, than it turns and
    /// leans.
    fn come(&mut self, wanted: Vec2, last: Option<Vec2>, most: f32) -> Vec2 {
        self.lies = Vec2::new(self.lies.x + short_way(wanted.x - self.lies.x).clamp(-most, most), self.lies.y + (wanted.y - self.lies.y).clamp(-most, most));
        if let Some(last) = last {
            let off = Vec2::new(short_way(self.lies.x - last.x), self.lies.y - last.y);
            self.lies = last + Vec2::new(off.x.clamp(-self.turns, self.turns), off.y.clamp(-self.leans[0], self.leans[1]));
        }
        self.lies
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The salamander's joints, about: its hips, its back, its withers, its
    /// neck and its head, and its tail, each as far as it turns.
    fn spine() -> Spine {
        let bone = |(z, turns): (f32, f32)| Bone { joint: Entity::PLACEHOLDER, rest: Vec3::new(0.0, 0.6, z), turns: turns.to_radians(), leans: [0.7; 2], lies: Vec2::ZERO, clip: None };
        let front = Vec3::Z * -1.57;
        Spine {
            root: Entity::PLACEHOLDER,
            rest: Transform::IDENTITY,
            back: [(1.02, 0.0), (0.7, 25.0), (0.3, 25.0), (-0.1, 25.0), (-0.5, 25.0), (-1.11, 20.0), (-1.25, 20.0), (-1.39, 20.0)].map(bone).to_vec(),
            tail: [(1.43, 35.0), (2.03, 40.0), (2.69, 40.0), (3.35, 40.0), (4.01, 40.0)].map(bone).to_vec(),
            withers: 5,
            front,
            end: front + Vec3::Z * 6.2,
            held: Vec3::ZERO,
            stood: None,
            facing: 0.0,
        }
    }

    /// Where each joint of it stands, from the actor, the tail's last end
    /// among them: by its bones as they are laid.
    fn joints(spine: &Spine) -> Vec<Vec3> {
        let (hips, root) = spine.stands();
        let mut out = Vec::new();
        for chain in [&spine.back, &spine.tail] {
            let mut at = root + hips * spine.back[0].rest;
            let mut last = &spine.back[0];
            for bone in chain {
                at += laid(last.lies, spine.facing) * (bone.rest - last.rest);
                last = bone;
                out.push(at);
            }
            if std::ptr::eq(chain, &spine.tail) {
                out.push(at + laid(last.lies, spine.facing) * (spine.end + Vec3::Y * 0.6 - last.rest));
            }
        }
        out
    }

    const APART: f32 = 1.732;

    /// Lays `spine` along `line` over level ground, facing `facing`.
    fn on_level(spine: &mut Spine, line: &[Vec2], facing: f32) {
        let actor = Vec3::new(line[0].x, 0.0, line[0].y);
        let curve = Curve::over(line, actor, facing, spine.behind(spine.end), spine.lift(), |_, _| Some((Qrz::default(), 0.0)), |_, _| None);
        spine.pose(&curve, actor, facing, 0.0);
    }

    /// The middles of tiles from the origin back, each a tile from the last
    /// along the bearings, in sixths of a circle.
    fn tiles(turns: &[i32]) -> Vec<Vec2> {
        let mut at = Vec2::ZERO;
        std::iter::once(at).chain(turns.iter().map(|&turn| { at += Vec2::from_angle(turn as f32 * std::f32::consts::FRAC_PI_3) * APART; at })).collect()
    }

    /// Over any tiles it may come over, from anywhere in its front's, every
    /// joint of its back and its tail is on the line.
    #[test]
    fn every_joint_is_on_the_line() {
        for turns in [[0, 0, 0, 0, 0], [0, 1, 1, 2, 3], [0, 1, 0, 1, 0], [0, 1, 2, 3, 4], [0, 0, -1, -2, -2]] {
            for ahead in [-0.6, 0.0, 0.6] {
                let tiles = tiles(&turns);
                let front = tiles[0] + (tiles[0] - tiles[1]) / APART * ahead;
                let line = line(front, &tiles);
                let way = front - line[1];
                let facing = (-way.x).atan2(-way.y);
                let mut spine = spine();
                on_level(&mut spine, &line, facing);
                let off = |at: Vec3| {
                    let at = front + (Quat::from_rotation_y(facing) * at).xz();
                    line.windows(2).map(|pair| {
                        let way = pair[1] - pair[0];
                        let t = ((at - pair[0]).dot(way) / way.length_squared().max(1e-9)).clamp(0.0, 1.0);
                        (pair[0] + way * t).distance(at)
                    }).fold(f32::INFINITY, f32::min)
                };
                for (k, at) in joints(&spine).into_iter().enumerate().filter(|(k, _)| *k <= 5 || *k >= 8) {
                    assert!(off(at) < 0.15, "over {turns:?}, {ahead} ahead: joint {k} is {} off the line", off(at));
                }
                assert!((joints(&spine).iter().map(|at| at.y).fold(f32::INFINITY, f32::min) - 0.6).abs() < 1e-3, "on the level it lies level");
            }
        }
    }

    /// As its front goes from one tile to the next, and as it backs the same
    /// way, no part of it goes further than its front does, but by the little
    /// the line itself comes over to where that crossed.
    #[test]
    fn no_part_of_it_slides() {
        // Through the middles of the edges, and well to one side of them
        for (turns, aside) in [([0, 1, 1, 0, -1, -1, 0, 0, 0, 0], 0.0), ([0; 10], 0.4)] {
            let all = tiles(&turns);
            let mut last: Option<Vec<Vec2>> = None;
            for step in 0..160 {
                // From the middle of the fourth tile on to the middle of the first
                let gone = 3.0 - step as f32 / 160.0 * 3.0;
                let (next, part) = (gone.floor() as usize, gone.fract());
                let front = all[next].lerp(all[next + 1], part) + Vec2::Y * aside;
                let on = if part > 0.5 { next + 1 } else { next };
                let line = line(front, &all[on..]);
                let way = front - line[1];
                let facing = (-way.x).atan2(-way.y);
                let mut spine = spine();
                on_level(&mut spine, &line, facing);
                let now: Vec<Vec2> = joints(&spine).into_iter().map(|at| front + (Quat::from_rotation_y(facing) * at).xz()).collect();
                if let Some(last) = &last {
                    // The hips and all behind them
                    let most = now.iter().zip(last).skip(8).chain(now.iter().zip(last).take(1)).map(|(now, last)| now.distance(*last)).fold(0.0, f32::max);
                    assert!(most < 0.1, "at {gone} a joint went {most} as its front went {}", APART * 3.0 / 160.0);
                }
                last = Some(now);
            }
        }
    }

    /// Looking aside it turns its neck and its head and nothing behind them,
    /// no further than they turn; and up a slope it lies as that does.
    #[test]
    fn its_head_looks_about_and_its_body_lies_on_the_ground() {
        let tiles = tiles(&[0, 0, 0, 0, 0]);
        let line = line(tiles[0], &tiles);
        let ahead = std::f32::consts::FRAC_PI_2;
        let mut spine = spine();
        on_level(&mut spine, &line, ahead + 1.0);
        let world = |bone: &Bone| short_way(bone.lies.x - ahead);
        assert!(spine.back[..5].iter().chain(&spine.tail).all(|bone| world(bone).abs() < 0.02), "its feet stay: {:?}", spine.back.iter().map(world).collect::<Vec<_>>());
        let withers = Quat::from_rotation_y(ahead + 1.0) * joints(&spine)[5];
        assert!(withers.distance(Vec3::new(0.46, 0.6, 0.0)) < 0.02, "nor do its withers go: {withers}");
        assert!((world(spine.back.last().unwrap()) - 1.0).abs() < 0.02, "and it looks aside");

        let curve = Curve::over(&line, Vec3::ZERO, ahead, spine.behind(spine.end), spine.lift(), |at, _| Some((Qrz::default(), -at.x * 0.5)), |_, _| None);
        spine.stood = None;
        spine.pose(&curve, Vec3::ZERO, ahead, 0.0);
        let rise = 0.5f32.atan();
        assert!(spine.back[..5].iter().chain(&spine.tail).all(|bone| (bone.lies.y - rise).abs() < 0.02), "{:?}", spine.back.iter().map(|bone| bone.lies.y).collect::<Vec<_>>());
    }

    /// Over a ledge as high as it goes, up it and down it, over a blockade and
    /// down into a hollow of two tiles, every joint of its back and its tail
    /// stands off the rock, bent no sharper than the rig bends it, none is
    /// flung as its front goes from the level onto the face and off it again,
    /// and at any pace it is where it is at none.
    #[test]
    fn it_lies_over_a_face_off_the_rock() {
        let ledge = 3.0 * common::grid::RISE;
        let blockade = common::building::BLOCKADE_HEIGHT;
        // How high the ground is past each place along the way, east
        let grounds: [(&str, &[(f32, f32)]); 6] = [
            ("up a ledge", &[(0.0, ledge)]),
            ("down one", &[(0.0, -ledge)]),
            ("up two levels", &[(0.0, 2.0 * common::grid::RISE)]),
            ("over a blockade", &[(0.0, blockade), (APART, 0.0)]),
            ("into a hollow", &[(0.0, -ledge), (2.0 * APART, 0.0)]),
            ("down a stair", &[(0.0, -ledge), (APART, -2.0 * ledge)]),
        ];
        for (name, steps) in grounds {
            let on = |x: f32| steps.iter().rposition(|step| x >= step.0).map_or(0, |k| k + 1);
            let height = |k: usize| if k == 0 { 0.0 } else { steps[k - 1].1 };
            // Its front's way: along the level, and up and down each face
            let mut way = vec![Vec2::new(-4.0, 0.0)];
            for (k, step) in steps.iter().enumerate() {
                way.extend([Vec2::new(step.0, height(k)), Vec2::new(step.0, height(k + 1))]);
            }
            way.push(Vec2::new(way.last().unwrap().x + 9.0, way.last().unwrap().y));
            let gone = gone(&way);
            let whole = *gone.last().unwrap();
            // How far a place is from the rock, in it below nothing
            let clear = |at: Vec2| {
                let near = way.windows(2).map(|pair| {
                    let along = pair[1] - pair[0];
                    let t = ((at - pair[0]).dot(along) / along.length_squared()).clamp(0.0, 1.0);
                    (pair[0] + along * t).distance(at)
                }).fold(f32::INFINITY, f32::min);
                if at.y < height(on(at.x)) { -near } else { near }
            };
            let mut last: Option<Vec<Vec3>> = None;
            let mut running = spine();
            for n in 0..=(whole / 0.05) as usize {
                let far = n as f32 * 0.05;
                let k = gone.partition_point(|&gone| gone <= far).clamp(1, way.len() - 1);
                let front = way[k - 1].lerp(way[k], (far - gone[k - 1]) / (gone[k] - gone[k - 1]));
                // On a face it stands on the lower side of it
                let front = Vec2::new(front.x + if way[k].y < way[k - 1].y { 0.005 } else if way[k].y > way[k - 1].y { -0.005 } else { 0.0 }, front.y);
                let line = [Vec2::new(front.x, 0.0), Vec2::new(front.x - 50.0, 0.0)];
                let actor = Vec3::new(front.x, front.y, 0.0);
                let facing = -std::f32::consts::FRAC_PI_2;
                let mut spine = spine();
                let floor = |at: Vec2, _: f32| Some((Qrz { q: on(at.x) as i32, r: 0, z: 0 }, height(on(at.x))));
                let curve = Curve::over(&line, actor, facing, spine.behind(spine.end), spine.lift(), floor, |_, _| Some(true));
                spine.pose(&curve, actor, facing, 0.0);
                let world = |spine: &Spine| -> Vec<Vec3> { joints(spine).into_iter().map(|at| actor + Quat::from_rotation_y(facing) * at).collect() };
                let now = world(&spine);
                // Laid from where it last was, with no time to come round in
                running.pose(&curve, actor, facing, 0.0);
                let off = world(&running).iter().zip(&now).map(|(at, now)| at.distance(*now)).fold(0.0, f32::max);
                assert!(off < 0.05, "{name}: {far} on, at a run it lies {off} off");
                for (k, at) in now.iter().enumerate() {
                    let clear = clear(at.xy());
                    // The tail is thinner than the back, and its bones longer
                    assert!(clear > if k < spine.back.len() { 0.3 } else { 0.15 }, "{name}: {far} on, joint {k} is {clear} off the rock at {at}");
                }
                if let Some(last) = &last {
                    let (k, most) = now.iter().zip(last).map(|(now, last)| now.distance(*last)).enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
                    assert!(most < 0.2, "{name}: {far} on, joint {k} went {most} as its front went 0.05");
                }
                last = Some(now);
            }
        }
    }

    /// Down a hole a tile wide to a foe at the bottom its jaws come to the
    /// height of a person's head, over the foe and out of the rock, from
    /// however deep it reaches; and nothing of it is flung as it goes in.
    #[test]
    fn its_jaws_come_down_to_a_persons_head() {
        for levels in [2.0, 3.0, 4.0] {
            let deep = levels * common::grid::RISE;
            let hole = |x: f32| (0.0..APART).contains(&x);
            let floor = |at: Vec2, _: f32| Some((Qrz { q: hole(at.x) as i32 + 2 * (at.x >= APART) as i32, r: 0, z: 0 }, if hole(at.x) { -deep } else { 0.0 }));
            let mut last: Option<Vec<Vec3>> = None;
            let down = deep - common_bevy::systems::movement::HANGS;
            for n in 0..=((2.0 + down) / 0.05).ceil() as usize {
                let gone = (n as f32 * 0.05 - 2.0).min(down);
                let actor = if gone < 0.0 { Vec3::new(gone, 0.0, 0.0) } else { Vec3::new(0.005, -gone, 0.0) };
                let line = [Vec2::new(actor.x, 0.0), Vec2::new(actor.x - 50.0, 0.0)];
                let facing = -std::f32::consts::FRAC_PI_2;
                let mut spine = spine();
                let curve = Curve::over(&line, actor, facing, spine.behind(spine.end), spine.lift(), floor, |_, _| Some(true));
                spine.pose(&curve, actor, facing, 0.0);
                let now: Vec<Vec3> = joints(&spine).into_iter().map(|at| actor + Quat::from_rotation_y(facing) * at).collect();
                if let Some(last) = &last {
                    let most = now.iter().zip(last).map(|(now, last)| now.distance(*last)).fold(0.0, f32::max);
                    assert!(most < 0.4, "{levels} levels, {gone} in, a joint went {most}");
                }
                let head = spine.back.last().unwrap();
                let nose = now[spine.back.len() - 1] + laid(head.lies, 0.0) * (Vec3::Z * (spine.front.z - NOSE - head.rest.z));
                assert!(!(gone >= down) || (0.9..2.1).contains(&(nose.y + deep)) && hole(nose.x), "{levels} levels down its nose is {} over the floor, {} in", nose.y + deep, nose.x);
                last = Some(now);
            }
        }
    }
}
