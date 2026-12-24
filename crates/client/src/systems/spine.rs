//! A body longer than a tile, as it lies: from its position back over the
//! tiles its front has come over (`Behind`), through the middle of each edge
//! it crossed and round in between, every joint of its back and its tail on
//! that line and on the ground under it. From its withers on, its neck and
//! its head go the way the actor faces, so it looks about with its feet where
//! they are. Each joint turns and leans no further than the rig says. A clip is played as it is made, on a straight body, and all of
//! this is laid over it.
//!
//! The line is made of the tiles alone, so whoever sees the body has it lie
//! the same, however late they met it.

use std::collections::{HashMap, HashSet};

use bevy::{gltf::GltfNode, prelude::*};

use common_bevy::{
    components::{behind::{is_long, Behind}, entity_type::{actor::ActorIdentity, EntityType}, position::VisualPosition, status::Status, Loc},
    resources::map::Map,
    systems::movement::{short_way, support_y_from},
};
use qrz::Qrz;

use crate::{resources::RenderOrigin, systems::{actor::actor_name, animator::Rig, equipment::{rig, Worn}}};

/// Exponential decay constant of the easing of each joint: the line goes by
/// the middles of edges its front may have crossed beside, and a joint comes
/// onto it.
const EASE: f32 = 12.0;

/// Points the line has to a tile: near enough that a joint between two is
/// on the round of it.
const ROUND: usize = 6;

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
    /// Where its joint rests, from the rig's root
    rest: Vec3,
    /// How far it turns off the one it hangs from, to either side, and how
    /// far its front leans down and up, in radians
    turns: f32,
    leans: [f32; 2],
    /// Its bearing off the way the actor faces, to its left, and how far its
    /// front is up, eased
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
    /// Where the joint of its withers is on the ground, from the actor
    held: Vec3,
    laid: bool,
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
            let rest = std::iter::once(joint).chain(parents.iter_ancestors(joint).take_while(|&e| e != root))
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
        let front = Vec3::Z * (common::body::NOSE - frame.reach);
        let mut spine = Spine { root, rest, back, tail, withers, front, end: front + Vec3::Z * frame.rear, held: Vec3::ZERO, laid: false };
        spine.held = Vec3::Z * spine.behind(spine.back[withers].rest);
        commands.entity(body).insert(spine);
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
    mut spines: Query<(Entity, &mut Spine, &Behind, &Loc, Option<&EntityType>, Option<&Status>)>,
    mut transforms: Query<&mut Transform>,
    parents: Query<&ChildOf>,
    map: Res<Map>,
    origin: Res<RenderOrigin>,
    time: Res<Time>,
) {
    for (ent, mut spine, behind, &loc, typ, status) in &mut spines {
        let Ok(&actor) = transforms.get(ent) else { continue };
        let draft = ActorIdentity::draft_of(typ, status);
        let ground = |at: Vec2, near: f32| {
            let floor = map.stood(origin.tile_at(&map, Vec3::new(at.x, near, at.y)));
            floor.map_or(near, |floor| support_y_from(origin.tile(), at, floor, draft, &map))
        };
        // What is drawn is ahead of its `Loc` or behind it by a moment
        let on: Qrz = origin.tile_at(&map, actor.translation);
        let mut behind = behind.clone();
        if on.flat_distance(&loc) == 1 {
            behind.follow(Loc::new(on), &map);
        }
        let at = if on.flat_distance(&loc) <= 1 { on } else { *loc };
        let tiles: Vec<Vec2> = std::iter::once(at).chain(behind.left().iter().map(|tile| **tile)).map(|tile| origin.render_tile(&map, tile).xz()).collect();
        let line = line(actor.translation.xz(), &tiles);

        let facing = actor.rotation.to_euler(EulerRot::YXZ).0;
        let step = if spine.laid { 1.0 - (-EASE * time.delta_secs()).exp() } else { 1.0 };
        spine.laid = true;
        spine.pose(&line, actor.translation.y, facing, ground, step);

        let (hips, at) = spine.stands();
        let Spine { root, rest, back, tail, .. } = &mut *spine;
        if let Ok(mut root) = transforms.get_mut(*root) {
            root.set_if_neq(Transform { translation: at + hips * rest.translation, rotation: hips * rest.rotation, ..*rest });
        }
        // The hips are laid by the root; each other bone by what it lies off
        // the one it hangs from
        let from = hips * rest.rotation;
        let within = |lies: Vec2| from.inverse() * laid(lies) * rest.rotation;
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

/// How a bone is turned that lies `lies` off the way the actor faces
/// ([`Bone::lies`]).
fn laid(lies: Vec2) -> Quat {
    Quat::from_rotation_y(lies.x) * Quat::from_rotation_x(lies.y)
}

/// The line a body lies along from `front` back, over tiles by their
/// middles, the front's first: round each from edge to edge, by the middles
/// of the edges it crossed, and on straight past the last. In the front's
/// own it comes round only as that turns off the way it came in, so the line
/// is the same as it leaves a tile and as it is in the next.
fn line(front: Vec2, tiles: &[Vec2]) -> Vec<Vec2> {
    let mut line = vec![front];
    for (k, pair) in tiles.windows(2).enumerate() {
        let edge = (pair[0] + pair[1]) / 2.0;
        let from = *line.last().unwrap();
        let over = if k > 0 { pair[0] } else {
            let (half, way) = (pair[0].distance(edge), (pair[0] - edge).normalize_or_zero());
            edge + way * (front - edge).dot(way).clamp(0.0, half)
        };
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

/// The first point along `line`, from the one at `at` on, `apart` from
/// `from`, and which stretch of it that is on.
fn along(line: &[Vec2], at: usize, from: Vec2, apart: f32) -> (Vec2, usize) {
    for (k, pair) in line.windows(2).enumerate().skip(at) {
        if pair[1].distance(from) < apart {
            continue;
        }
        // Where the stretch leaves the circle about `from`
        let (way, off) = (pair[1] - pair[0], pair[0] - from);
        let (a, b, c) = (way.length_squared(), off.dot(way), off.length_squared() - apart * apart);
        let t = (-b + (b * b - a * c).max(0.0).sqrt()) / a.max(1e-9);
        return (pair[0] + way * t.clamp(0.0, 1.0), k);
    }
    (line.last().copied().unwrap_or(from), line.len())
}

impl Spine {
    /// How far behind the actor's position what rests at `rest` is.
    fn behind(&self, rest: Vec3) -> f32 {
        rest.z - self.front.z
    }

    /// Turns each bone by `step` of what is left toward where `line` has it,
    /// from the actor's position at the height `feet`, at the height `ground`
    /// has there near another; from its withers on, the way it faces,
    /// `facing`.
    fn pose(&mut self, line: &[Vec2], feet: f32, facing: f32, ground: impl Fn(Vec2, f32) -> f32, step: f32) {
        // Every joint behind its position, nearest first, and the body's end
        let behind = |rest: Vec3| rest.z - self.front.z;
        let mut stops: Vec<f32> = self.back[..=self.withers].iter().rev().chain(&self.tail).map(|bone| behind(bone.rest)).filter(|&stop| stop > 0.0).collect();
        stops.push(behind(self.end));
        // A tail's first joint may rest beside the hips'
        stops.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        let (mut at, mut stretch, mut gone) = (Vec3::new(line[0].x, feet, line[0].y), 0, 0.0);
        let mut points = vec![(0.0, at)];
        for stop in stops {
            let (next, on) = along(line, stretch, at.xz(), stop - gone);
            at = Vec3::new(next.x, ground(next, at.y), next.y);
            (stretch, gone) = (on, stop);
            points.push((stop, at));
        }
        // How the body lies over the stretch of itself about `middle`
        let lies = |middle: f32| {
            let k = points.windows(2).position(|pair| middle < pair[1].0).unwrap_or(points.len() - 2);
            let way = points[k].1 - points[k + 1].1;
            Vec2::new(short_way((-way.x).atan2(-way.z) - facing), way.y.atan2(way.xz().length()))
        };

        let withers = Quat::from_rotation_y(-facing) * (points[1].1 - points[0].1);
        self.held += (withers - self.held) * step;
        let mut last = Vec2::ZERO;
        for k in 0..self.back.len() {
            // It carries the body from its joint to the next ahead
            let wanted = if k < self.withers { lies((behind(self.back[k].rest) + behind(self.back[k + 1].rest)) / 2.0) } else { Vec2::ZERO };
            last = self.back[k].come(wanted, (k > 0).then_some(last), step);
        }
        let mut last = self.back[0].lies;
        for k in 0..self.tail.len() {
            let ends = self.tail.get(k + 1).map_or(behind(self.end), |next| behind(next.rest));
            let wanted = lies((behind(self.tail[k].rest) + ends) / 2.0);
            last = self.tail[k].come(wanted, Some(last), step);
        }
    }

    /// How its hips are turned, and where the rig's root stands from the
    /// actor for its withers to be where they are held.
    fn stands(&self) -> (Quat, Vec3) {
        let hips = laid(self.back[0].lies);
        let at = self.back[..=self.withers].windows(2)
            .fold(hips * self.back[0].rest, |at, pair| at + laid(pair[0].lies) * (pair[1].rest - pair[0].rest));
        (hips, self.held + Vec3::Y * self.back[self.withers].rest.y - at)
    }
}

impl Bone {
    /// Comes `step` of the way to lying as `wanted`, no further off the one
    /// it hangs from, which lies `last`, than it turns and leans.
    fn come(&mut self, wanted: Vec2, last: Option<Vec2>, step: f32) -> Vec2 {
        self.lies = Vec2::new(self.lies.x + short_way(wanted.x - self.lies.x) * step, self.lies.y + (wanted.y - self.lies.y) * step);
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
            laid: false,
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
                at += laid(last.lies) * (bone.rest - last.rest);
                last = bone;
                out.push(at);
            }
            if std::ptr::eq(chain, &spine.tail) {
                out.push(at + laid(last.lies) * (spine.end + Vec3::Y * 0.6 - last.rest));
            }
        }
        out
    }

    const APART: f32 = 1.732;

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
                spine.pose(&line, 0.0, facing, |_, _| 0.0, 1.0);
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
    /// the line itself is off where that crossed.
    #[test]
    fn no_part_of_it_slides() {
        let all = tiles(&[0, 1, 1, 0, -1, -1, 0, 0, 0, 0]);
        let mut last: Option<Vec<Vec2>> = None;
        for step in 0..160 {
            // From the middle of the fourth tile on to the middle of the first
            let gone = 3.0 - step as f32 / 160.0 * 3.0;
            let (next, part) = (gone.floor() as usize, gone.fract());
            let front = all[next].lerp(all[next + 1], part);
            let on = if part > 0.5 { next + 1 } else { next };
            let line = line(front, &all[on..]);
            let way = front - line[1];
            let facing = (-way.x).atan2(-way.y);
            let mut spine = spine();
            spine.pose(&line, 0.0, facing, |_, _| 0.0, 1.0);
            let now: Vec<Vec2> = joints(&spine).into_iter().map(|at| front + (Quat::from_rotation_y(facing) * at).xz()).collect();
            if let Some(last) = &last {
                // The hips and all behind them
                let most = now.iter().zip(last).skip(8).chain(now.iter().zip(last).take(1)).map(|(now, last)| now.distance(*last)).fold(0.0, f32::max);
                assert!(most < 0.1, "at {gone} a joint went {most} as its front went {}", APART * 3.0 / 160.0);
            }
            last = Some(now);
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
        spine.pose(&line, 0.0, ahead + 1.0, |_, _| 0.0, 1.0);
        let world = |bone: &Bone| short_way(bone.lies.x + ahead + 1.0 - ahead);
        assert!(spine.back[..5].iter().chain(&spine.tail).all(|bone| world(bone).abs() < 0.02), "its feet stay: {:?}", spine.back.iter().map(world).collect::<Vec<_>>());
        let withers = Quat::from_rotation_y(ahead + 1.0) * joints(&spine)[5];
        assert!(withers.distance(Vec3::new(0.46, 0.6, 0.0)) < 0.02, "nor do its withers go: {withers}");
        assert!((world(spine.back.last().unwrap()) - 1.0).abs() < 0.02, "and it looks aside");

        spine.pose(&line, 0.0, ahead, |at, _| -at.x * 0.5, 1.0);
        let rise = 0.5f32.atan();
        assert!(spine.back[..5].iter().chain(&spine.tail).all(|bone| (bone.lies.y - rise).abs() < 0.02), "{:?}", spine.back.iter().map(|bone| bone.lies.y).collect::<Vec<_>>());
    }
}
