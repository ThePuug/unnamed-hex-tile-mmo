//! What the bodies actors are drawn with declare that the game reads as
//! code, by the stem of each body's rig under `actors/`.

// How high the water stands over each body's root as its swim and tread
// float it, read from them at build time (`build.rs`). The root is the
// floating body's lowest point, so water this deep holds it clear of the
// bed. How high each body stands over its root, read from its mesh, and
// how far it reaches ahead of it. And which go on four legs, read from the
// feet of its rig.
include!(concat!(env!("OUT_DIR"), "/bodies.rs"));

/// How high the body `stem` stands, or None where there is no such body.
pub fn height(stem: &str) -> Option<f32> {
    HEIGHTS.iter().find(|(body, _)| *body == stem).map(|&(_, height)| height)
}

/// Whether the body `stem` goes on four legs.
pub fn four_legged(stem: &str) -> bool {
    FOUR_LEGGED.contains(&stem)
}

/// How far ahead of its root the body `stem` reaches, or None where there is
/// no such body.
pub fn reach(stem: &str) -> Option<f32> {
    REACHES.iter().find(|(body, _)| *body == stem).map(|&(_, reach)| reach)
}

/// How far ahead of an actor's position the nose of a body on four legs is,
/// in world units: less than a tile's middle is from its sides, so from
/// there it faces a cliff with its nose clear. The body is drawn to it.
pub const NOSE: f32 = 0.8;

/// The waterline the body `stem` floats at, or None for a body whose asset
/// declares no swim: it walks the bed at any depth.
pub fn waterline(stem: &str) -> Option<f32> {
    WATERLINES.iter().find(|(body, _)| *body == stem).map(|&(_, line)| line)
}
