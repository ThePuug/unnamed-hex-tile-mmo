//! The interface's signs: a few straight-sided shapes each, all of one colour,
//! cut as a skill icon's is, by the Interface Art Spec
//! (https://claude.ai/artifact/RBTrcMgxNLFAvwmNeitCZM). Each is drawn once, as
//! the client starts, white with a line of ink round it, and takes the colour its
//! node's picture is drawn through.

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use super::lettering::INK;

/// What a sign stands for.
#[derive(Clone, Component, Copy, Debug, PartialEq, Eq)]
#[require(ImageNode)]
pub enum Sign {
    Swing,
    Parry,
    Dash,
    Lock,
    Character,
    Build,
    Map,
    Plan,
    Help,
    Menu,
    Fight,
    Said,
    Home,
    Wagon,
    Tick,
    More,
    Less,
}

/// A sign's shapes lie on a square this many units across, and its line reaches
/// `LINE` further out.
const ACROSS: f32 = 24.0;
const LINE: f32 = 2.0;
/// How many pixels a unit is drawn by: a sign is shown at little over half that
/// and never at less, or its edges would crawl.
const FINE: f32 = 2.5;

type Shape = &'static [(f32, f32)];

impl Sign {
    const ALL: [Sign; 17] = [
        Sign::Swing, Sign::Parry, Sign::Dash, Sign::Lock, Sign::Character, Sign::Build, Sign::Map, Sign::Plan, Sign::Help, Sign::Menu,
        Sign::Fight, Sign::Said, Sign::Home, Sign::Wagon, Sign::Tick, Sign::More, Sign::Less,
    ];

    fn shapes(self) -> &'static [Shape] {
        match self {
            Sign::Swing => &[
                &[(4.0, 20.0), (7.0, 17.0), (9.0, 19.0), (6.0, 22.0)],
                &[(7.0, 13.0), (11.0, 17.0), (9.5, 18.5), (5.5, 14.5)],
                &[(9.0, 13.0), (19.0, 3.0), (21.0, 3.0), (21.0, 5.0), (11.0, 15.0)],
            ],
            Sign::Parry => &[&[(12.0, 2.0), (20.0, 5.0), (20.0, 12.0), (12.0, 22.0), (4.0, 12.0), (4.0, 5.0)]],
            Sign::Dash => &[
                &[(3.0, 5.0), (8.0, 5.0), (14.0, 12.0), (8.0, 19.0), (3.0, 19.0), (9.0, 12.0)],
                &[(11.0, 5.0), (16.0, 5.0), (22.0, 12.0), (16.0, 19.0), (11.0, 19.0), (17.0, 12.0)],
            ],
            Sign::Lock => &[
                &[(12.0, 1.0), (14.0, 7.0), (10.0, 7.0)],
                &[(23.0, 12.0), (17.0, 14.0), (17.0, 10.0)],
                &[(12.0, 23.0), (10.0, 17.0), (14.0, 17.0)],
                &[(1.0, 12.0), (7.0, 10.0), (7.0, 14.0)],
                &[(12.0, 9.0), (15.0, 12.0), (12.0, 15.0), (9.0, 12.0)],
            ],
            Sign::Character => &[
                &[(12.0, 2.0), (16.0, 4.5), (16.0, 9.0), (12.0, 11.5), (8.0, 9.0), (8.0, 4.5)],
                &[(4.0, 22.0), (6.0, 14.0), (12.0, 13.0), (18.0, 14.0), (20.0, 22.0)],
            ],
            Sign::Build => &[
                &[(4.0, 4.0), (15.0, 4.0), (18.0, 7.0), (18.0, 10.0), (4.0, 10.0)],
                &[(9.0, 10.0), (13.0, 10.0), (13.0, 22.0), (9.0, 22.0)],
            ],
            Sign::Map => &[
                &[(2.0, 5.0), (8.0, 3.0), (8.0, 19.0), (2.0, 21.0)],
                &[(9.0, 3.0), (15.0, 5.0), (15.0, 21.0), (9.0, 19.0)],
                &[(16.0, 5.0), (22.0, 3.0), (22.0, 19.0), (16.0, 21.0)],
            ],
            Sign::Plan => &[
                &[
                    (12.0, 2.0), (21.0, 7.0), (21.0, 17.0), (12.0, 22.0), (3.0, 17.0), (3.0, 7.0),
                    (6.0, 8.7), (6.0, 15.3), (12.0, 18.6), (18.0, 15.3), (18.0, 8.7), (12.0, 5.4),
                ],
                &[(12.0, 9.0), (15.0, 12.0), (12.0, 15.0), (9.0, 12.0)],
            ],
            Sign::Help => &[
                &[
                    (7.0, 8.0), (7.0, 5.0), (10.0, 2.0), (15.0, 2.0), (18.0, 5.0), (18.0, 9.0), (14.0, 13.0), (14.0, 16.0),
                    (10.0, 16.0), (10.0, 11.0), (14.0, 8.0), (14.0, 6.0), (11.0, 6.0), (11.0, 8.0),
                ],
                &[(10.0, 18.0), (14.0, 18.0), (14.0, 22.0), (10.0, 22.0)],
            ],
            Sign::Menu => &[
                &[(3.0, 5.0), (21.0, 5.0), (21.0, 8.0), (3.0, 8.0)],
                &[(3.0, 10.5), (21.0, 10.5), (21.0, 13.5), (3.0, 13.5)],
                &[(3.0, 16.0), (21.0, 16.0), (21.0, 19.0), (3.0, 19.0)],
            ],
            Sign::Fight => &[
                &[(3.0, 3.0), (6.0, 3.0), (21.0, 18.0), (18.0, 21.0), (3.0, 6.0)],
                &[(21.0, 3.0), (18.0, 3.0), (3.0, 18.0), (6.0, 21.0), (21.0, 6.0)],
            ],
            Sign::Said => &[&[(3.0, 4.0), (21.0, 4.0), (21.0, 16.0), (12.0, 16.0), (7.0, 21.0), (7.0, 16.0), (3.0, 16.0)]],
            Sign::Home => &[&[(12.0, 2.0), (22.0, 11.0), (19.0, 13.0), (19.0, 21.0), (14.0, 21.0), (14.0, 15.0), (10.0, 15.0), (10.0, 21.0), (5.0, 21.0), (5.0, 13.0), (2.0, 11.0)]],
            Sign::Wagon => &[
                &[(3.0, 13.0), (4.0, 6.0), (8.0, 3.0), (16.0, 3.0), (20.0, 6.0), (21.0, 13.0)],
                &[(5.0, 15.0), (8.0, 15.0), (10.0, 18.0), (8.0, 21.0), (5.0, 21.0), (3.0, 18.0)],
                &[(16.0, 15.0), (19.0, 15.0), (21.0, 18.0), (19.0, 21.0), (16.0, 21.0), (14.0, 18.0)],
            ],
            Sign::Tick => &[&[(2.0, 12.0), (5.0, 9.0), (10.0, 14.0), (19.0, 4.0), (22.0, 7.0), (10.0, 20.0)]],
            Sign::More => &[&[(12.0, 2.0), (23.0, 21.0), (1.0, 21.0)]],
            Sign::Less => &[&[(1.0, 3.0), (23.0, 3.0), (12.0, 22.0)]],
        }
    }
}

/// `sign`, its shapes `size` across and its line past that, in `colour`.
pub fn sign(sign: Sign, size: f32, colour: Color) -> impl Bundle {
    let whole = Val::Px(size * (ACROSS + 2.0 * LINE) / ACROSS);
    (sign, ImageNode { color: colour, ..default() }, Node { width: whole, height: whole, flex_shrink: 0.0, ..default() })
}

/// How far `at` lies outside a shape, under nought inside.
fn outside(shape: Shape, at: Vec2) -> f32 {
    let (mut near, mut within) = (f32::MAX, false);
    for (k, &to) in shape.iter().enumerate() {
        let (from, to) = (Vec2::from(shape[(k + shape.len() - 1) % shape.len()]), Vec2::from(to));
        let (along, off) = (to - from, at - from);
        near = near.min((off - along * (off.dot(along) / along.length_squared()).clamp(0.0, 1.0)).length());
        if (from.y > at.y) != (to.y > at.y) && at.x < from.x + along.x * (at.y - from.y) / along.y {
            within = !within;
        }
    }
    if within { -near } else { near }
}

fn draw(sign: Sign) -> Image {
    let side = ((ACROSS + 2.0 * LINE) * FINE).round() as u32;
    let ink = INK.to_srgba();
    let pixels = (0..side * side).flat_map(|k| {
        let at = (Vec2::new((k % side) as f32, (k / side) as f32) + 0.5) / FINE - LINE;
        let off = sign.shapes().iter().map(|shape| outside(shape, at)).fold(f32::MAX, f32::min);
        let covers = |reach: f32| ((reach - off) * FINE + 0.5).clamp(0.0, 1.0);
        let white = covers(0.0);
        let [red, green, blue] = [ink.red, ink.green, ink.blue].map(|ink| ink + (1.0 - ink) * white);
        [red, green, blue, covers(LINE - 0.5 / FINE)].map(|part| (part * 255.0).round() as u8)
    });
    let size = Extent3d { width: side, height: side, depth_or_array_layers: 1 };
    Image::new(size, TextureDimension::D2, pixels.collect(), TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD)
}

#[derive(Resource)]
struct Drawn([Handle<Image>; Sign::ALL.len()]);

pub struct SignsPlugin;

impl Plugin for SignsPlugin {
    fn build(&self, app: &mut App) {
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        let drawn = Sign::ALL.map(|sign| images.add(draw(sign)));
        app.insert_resource(Drawn(drawn));
        app.add_systems(PostUpdate, show.before(bevy::ui::UiSystems::Prepare));
    }
}

fn show(drawn: Res<Drawn>, mut signs: Query<(&Sign, &mut ImageNode), Changed<Sign>>) {
    for (&sign, mut image) in &mut signs {
        image.image = drawn.0[sign as usize].clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sign is found by its place, and its line stays on its picture.
    #[test]
    fn every_sign_has_its_place_and_lies_within_its_square() {
        for (at, sign) in Sign::ALL.into_iter().enumerate() {
            assert_eq!(sign as usize, at);
            assert!(sign.shapes().iter().flat_map(|shape| shape.iter()).all(|&(x, y)| (0.0..=ACROSS).contains(&x) && (0.0..=ACROSS).contains(&y)), "{sign:?}");
        }
    }

    #[test]
    fn what_lies_in_a_shape_is_under_nought() {
        let square: Shape = &[(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)];
        assert_eq!(outside(square, Vec2::new(2.0, 2.0)), -2.0);
        assert_eq!(outside(square, Vec2::new(7.0, 2.0)), 3.0);
    }
}
