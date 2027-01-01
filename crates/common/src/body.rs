//! What the bodies actors are drawn with declare that the game reads as
//! code, by the stem of each body's rig under `actors/`.

// How high the water stands over each body's root as its swim and tread
// float it, read from them at build time (`build.rs`). The root is the
// floating body's lowest point, so water this deep holds it clear of the
// bed. How high each body stands over its root, read from its mesh. And
// which go on four legs, read from the feet of its rig, and how each of
// those is laid out along its trunk. And how wide each is. All of them at
// the size it stands.
include!(concat!(env!("OUT_DIR"), "/bodies.rs"));

/// How high the body `stem` stands, or None where there is no such body.
pub fn height(stem: &str) -> Option<f32> {
    HEIGHTS.iter().find(|(body, _)| *body == stem).map(|&(_, height)| height)
}

/// Half the width of a person, standing: the least an upright body is drawn
/// off rock by, and what any is whose own is not known.
pub const PERSON: f32 = 0.3;

/// The most a body is drawn off rock by, however wide it is: past half the
/// side of a tile it has no room in a way a tile wide.
pub const WIDEST: f32 = 0.45;

/// How far the body `stem` is drawn off rock: half its trunk's width on four
/// legs, and upright no less than a [`PERSON`].
pub fn radius(stem: &str) -> f32 {
    let half = HALF_WIDTHS.iter().find(|(body, _)| *body == stem).map_or(PERSON, |&(_, half)| half);
    if four_legged(stem) { half } else { half.max(PERSON) }.min(WIDEST)
}

/// Whether the body `stem` goes on four legs.
pub fn four_legged(stem: &str) -> bool {
    frame(stem).is_some()
}

/// How far ahead of an actor's position the nose of a body on four legs is,
/// in world units: less than a tile's middle is from its sides, so from
/// there it faces a cliff with its nose clear. The body is drawn to it.
pub const NOSE: f32 = 0.8;

/// How a body on four legs is laid out along its trunk, in world units: its
/// position is [`NOSE`] behind its nose, and what is behind that trails it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// How far ahead of its root its nose is
    pub reach: f32,
    /// How far behind its position its hips are, which its trunk is drawn
    /// round by
    pub hips: f32,
    /// How far behind its position its rear end is
    pub rear: f32,
    /// How far its back, its neck and its head turn between them, in
    /// radians: the most its trunk lies off the way it faces
    pub bends: f32,
    /// How high it stands
    pub height: f32,
}

impl Frame {
    /// How far behind its position the point its hind legs stand by is, the
    /// distance between the two it stands by: as far in from its rear as its
    /// position is from its nose. A body no longer than the two stands by its
    /// position alone.
    pub fn hind(&self) -> f32 {
        (self.rear - NOSE).max(0.0)
    }

    /// Whether it is so long and low that it slinks, up and down faces and
    /// over what is in its way: lower than half as high as its fore and its
    /// hind legs are apart. A tail makes none one.
    pub fn slinks(&self) -> bool {
        2.0 * self.height < self.hips
    }
}

/// Every body on four legs, as [`frame`] has it.
pub fn frames() -> impl Iterator<Item = Frame> {
    FRAMES.iter().filter_map(|(stem, _)| frame(stem))
}

/// How the body `stem` is laid out, or None for one that is not on four
/// legs.
pub fn frame(stem: &str) -> Option<Frame> {
    FRAMES.iter().find(|(body, _)| *body == stem).map(|&(_, [reach, hips, rear, bends])| {
        let back = reach - NOSE;
        Frame { reach, hips: hips + back, rear: rear + back, bends, height: height(stem).expect("a body stands some way high") }
    })
}

/// The waterline the body `stem` floats at, or None for a body whose asset
/// declares no swim: it walks the bed at any depth.
pub fn waterline(stem: &str) -> Option<f32> {
    WATERLINES.iter().find(|(body, _)| *body == stem).map(|&(_, line)| line)
}
