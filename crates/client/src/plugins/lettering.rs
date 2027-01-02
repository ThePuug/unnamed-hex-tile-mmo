//! What the interface's words are set in, and how they stand on the world.
//! Its look is the Interface Art Spec's,
//! https://claude.ai/artifact/RBTrcMgxNLFAvwmNeitCZM, which is changed first.
//!
//! Text that names no font is set in the words' face, which stands in the
//! place of Bevy's own. A name or a heading is a [`heading`], a number that is
//! read at a glance a [`number`], and a sign of the glyph font, alone or among
//! words, is in [`signs`].

use std::fmt::Display;

use bevy::{
    math::Affine2,
    platform::collections::HashMap,
    prelude::*,
    render::{Extract, ExtractSchedule, RenderApp},
    text::{FontWeight, TextLayoutInfo},
    ui::{CalculatedClip, ComputedStackIndex, ComputedUiTargetCamera, UiGlobalTransform},
    ui_render::{extract_text_shadows, stack_z_offsets, ExtractedGlyph, ExtractedUiItem, ExtractedUiNode, ExtractedUiNodes, RenderUiSystems, UiCameraMap},
};

/// What words on the world are written in, and the line round them, which is
/// also what is written with on stone.
pub const CREAM: Color = Color::srgb_u8(0xfb, 0xf4, 0xe2);
pub const INK: Color = Color::srgb_u8(0x21, 0x1d, 0x16);

/// What matters less than what stands beside it on the world.
pub const LESSER: Color = Color::srgb_u8(0xdd, 0xd5, 0xc2);

/// What is on, earned or chosen; and what threatens or is refused.
pub const GOLD: Color = Color::srgb_u8(0xf6, 0xd4, 0x4a);
pub const THREAT: Color = Color::srgb_u8(0xff, 0x9a, 0x7c);

const WORDS: &str = "FiraSansCondensed-Bold.ttf";
const NUMBERS: &str = "FiraSansCondensed-ExtraBold.ttf";
const HEADINGS: &str = "AlegreyaSC-Bold.ttf";
const SIGNS: &str = "IosevkaNerdFont-Regular.ttf";

/// How many times a letter is drawn again for its line: eight round it and one
/// under.
const LINES: usize = 9;
/// From what size on a letter's line is the thicker.
const LARGE: f32 = 18.0;

pub struct LetteringPlugin;

impl Plugin for LetteringPlugin {
    fn build(&self, app: &mut App) {
        let mut fonts = app.world_mut().resource_mut::<Assets<Font>>();
        fonts.insert(AssetId::default(), read(WORDS)).expect("the default font has a place of its own");
        let set = [NUMBERS, HEADINGS, SIGNS].map(|font| fonts.add(read(font)));
        app.insert_resource(Set(set));
        let Some(render) = app.get_sub_app_mut(RenderApp) else { return };
        // Behind the letters it is the line of, which are drawn in the order
        // they are taken
        render.add_systems(ExtractSchedule, ink.in_set(RenderUiSystems::ExtractTextShadows).after(extract_text_shadows));
    }
}

/// The fonts asked for by their family's name, which one is known by for as
/// long as it is held.
#[derive(Resource)]
struct Set(#[allow(dead_code)] [Handle<Font>; 3]);

/// The font in `file`, read as the client starts: text laid out before its font
/// has loaded shows nothing, and the first screen is text.
fn read(file: &str) -> Font {
    let path = crate::ASSETS.join("fonts").join(file);
    Font::from_bytes(std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display())))
}

/// A name, or what stands over a panel.
pub fn heading(size: f32) -> TextFont {
    TextFont { font: FontSource::family("Alegreya SC"), font_size: FontSize::Px(size), weight: FontWeight::BOLD, ..default() }
}

/// A number read at a glance.
pub fn number(size: f32) -> TextFont {
    TextFont { font: FontSource::family("Fira Sans Condensed"), font_size: FontSize::Px(size), weight: FontWeight::EXTRA_BOLD, ..default() }
}

/// Words with the glyph font's signs among them.
pub fn signs(size: f32) -> TextFont {
    TextFont { font: FontSource::list([FontSource::default(), FontSource::family("Iosevka Nerd Font")]), font_size: FontSize::Px(size), ..default() }
}

/// `sign` and the `words` after it: a sign of the glyph font is drawn wider than
/// the room it takes, and a plain space leaves it over the first letter.
pub fn beside(sign: impl Display, words: impl Display) -> String {
    format!("{sign}\u{2002}{words}")
}

/// Words that stand on the world, or on a picture, with nothing laid behind
/// them: a line of ink runs round every letter, and a little further under it.
/// It fades as they do. It is put on with the text and not after, since what is
/// drawn is looked at again only as the text, its colour or its place changes.
#[derive(Component, Clone, Copy, Default)]
pub struct Inked;

/// How far off a letter its line is drawn from, over and over: round it `wide`,
/// and once more under it.
fn round(wide: f32) -> [Vec2; LINES] {
    std::array::from_fn(|k| if k == LINES - 1 { Vec2::new(0.0, wide + 1.0) } else { Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_4) * wide })
}

/// How clear each of a letter's lines is drawn for a letter `alpha` clear: where
/// all of them lie over each other, behind it, they are as clear as it is and no
/// more, or one that fades goes dark.
fn each(alpha: f32) -> f32 {
    1.0 - (1.0 - alpha.clamp(0.0, 1.0)).powf(1.0 / LINES as f32)
}

/// Draws the line: every letter of an [`Inked`] text again in ink, behind it.
fn ink(
    mut commands: Commands,
    extracted: ResMut<ExtractedUiNodes>,
    texts: Extract<Query<(&ComputedNode, &ComputedStackIndex, &UiGlobalTransform, &ComputedUiTargetCamera, &InheritedVisibility, Option<&CalculatedClip>, &TextLayoutInfo, &TextFont, &TextColor), With<Inked>>>,
    cameras: Extract<UiCameraMap>,
) {
    let extracted = extracted.into_inner();
    let mut cameras = cameras.get_mapper();
    for main in extracted.changed.iter() {
        let Ok((node, stack, transform, target, visible, clip, layout, font, colour)) = texts.get(main.entity()) else { continue };
        if !visible.get() || node.is_empty() {
            continue;
        }
        let Some(camera) = cameras.map(target) else { continue };
        let large = !matches!(font.font_size, FontSize::Px(size) if size < LARGE);
        let offsets = round(if large { 2.0 } else { 1.0 }).map(|offset| offset / node.inverse_scale_factor());
        let color = INK.with_alpha(each(colour.alpha())).to_linear();
        // Letters are drawn together that lie in one picture
        let mut pictures: HashMap<AssetId<Image>, Vec<ExtractedGlyph>> = HashMap::default();
        for glyph in &layout.glyphs {
            let letters = pictures.entry(glyph.atlas_info.texture).or_default();
            letters.extend(offsets.map(|offset| ExtractedGlyph { color, translation: glyph.position + offset, rect: glyph.atlas_info.rect }));
        }
        let lines = &mut extracted.uinodes.entry(*main).or_insert_with(|| (camera, default())).1;
        for (image, glyphs) in pictures {
            lines.insert(commands.spawn_empty().id(), ExtractedUiNode {
                z_order: stack.0 as f32 + stack_z_offsets::TEXT,
                image,
                clip: clip.cloned(),
                item: ExtractedUiItem::Glyphs { glyphs },
                transform: Affine2::from(*transform) * Affine2::from_translation(node.content_box().min),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every font the interface asks for is among the assets and goes by the
    /// name it is asked for by, or its text is set in another with no word said.
    #[test]
    fn every_font_goes_by_the_name_it_is_asked_for_by() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), ImagePlugin::default(), bevy::text::TextPlugin, LetteringPlugin));
        app.finish();
        app.cleanup();
        app.update();
        let mut fonts = app.world_mut().resource_mut::<bevy::text::FontCx>();
        for font in [heading(20.0), number(20.0), signs(20.0)] {
            for source in font.font.flatten() {
                if let FontSource::Family(name) = source {
                    assert!(fonts.collection.family_id(name).is_some(), "no font is called {name}");
                }
            }
        }
    }

    /// All of a letter's lines over each other are as clear as the letter.
    #[test]
    fn a_line_is_as_clear_as_its_letter() {
        for alpha in [0.0, 0.3, 0.5, 0.9, 1.0] {
            let together = 1.0 - (1.0 - each(alpha)).powi(LINES as i32);
            assert!((together - alpha).abs() < 1e-4, "{alpha} came to {together}");
        }
    }

    /// The line is as far off on every side, and further under the letter.
    #[test]
    fn a_line_goes_all_the_way_round() {
        let offsets = round(2.0);
        let (ring, under) = offsets.split_at(LINES - 1);
        assert!(ring.iter().all(|offset| (offset.length() - 2.0).abs() < 1e-5));
        assert!(ring.iter().copied().sum::<Vec2>().length() < 1e-5, "no side has more of it");
        assert!(under.iter().all(|offset| offset.y > 2.0));
    }
}
