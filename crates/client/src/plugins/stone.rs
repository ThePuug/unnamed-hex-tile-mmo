//! The stone the interface is cut of, by the Interface Art Spec,
//! https://claude.ai/artifact/RBTrcMgxNLFAvwmNeitCZM: a node with a [`Stone`]
//! is drawn as that piece of it, `shaders/stone.wesl` the one place its cuts,
//! its light and its tones are. What is the same on every piece of a kind is
//! one material, so a slot more costs nothing but its node.

use bevy::{
    platform::collections::HashMap,
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};
use common_bevy::components::Attribute;

/// A piece of stone, as large as its node. What lies in one is its child, but
/// for a frame, which lies over the picture it is round.
#[derive(Clone, Component, Copy, Debug, PartialEq)]
#[require(Node)]
pub enum Stone {
    /// A key's cap
    Cap,
    /// What a panel stands on, its underside along its foot ([`UNDER`])
    Slab,
    /// A hollow sunk in a slab, which nothing lies in
    Well,
    /// The ground a thing's picture stands on, by the attribute that leads what
    /// it gives
    Ground(Option<Attribute>),
    /// What is round a slot's picture
    Frame(Edge),
    /// A bar, filled from its left: pointed at both ends with no stone round it,
    /// or as tall as a number, which stands on it. One is a bar for good
    Rail { colour: Color, share: f32 },
    Bar { colour: Color, share: f32 },
    /// A small hexagon of one colour
    Hexagon(Color),
    /// A flat plate of one colour, cut at its corners: what is open or chosen
    /// stands on one ([`CHOSEN`])
    Plate(Color),
}

/// What a slot's frame says of what is in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    /// Round a picture
    Plain,
    /// Round nothing: what is behind it shows through
    Empty,
    /// Of stone of another colour
    Of(Color),
}

/// The line round what is sunk in a slab.
pub const SUNK: Color = Color::srgb_u8(0x56, 0x50, 0x41);
/// What is open or chosen among its like stands on, its words in [`ON_CHOSEN`].
pub const CHOSEN: Color = Color::srgb_u8(0x2b, 0x28, 0x21);
pub const ON_CHOSEN: Color = Color::srgb_u8(0xf6, 0xe0, 0x8a);
/// Words on stone for what cannot be done now.
pub const FADED: Color = Color::srgba(0.13, 0.11, 0.09, 0.5);
/// How thick a slab is under its face, its ink with it, and the room it leaves
/// round what it holds.
const UNDER: f32 = 14.0;
pub const ROOM: f32 = 24.0;
/// How dark the inside of an empty frame is.
const HOLLOW: f32 = 0.28;

/// How wide the whole of a frame round a picture `side` across is, and how far
/// in the picture lies: what `stone.wesl` draws, where a frame is fourteen times
/// as tall as its stone is wide, and the ink round it a pixel and a half.
pub const fn framed(side: f32) -> (f32, f32) {
    let whole = side * 7.0 / 6.0 + 3.0;
    (whole, 0.5 * (whole - side))
}

/// A slab that holds what `node` lays out, with room round it.
pub fn slab(node: Node) -> impl Bundle {
    let room = Val::Px(ROOM);
    (Node { padding: UiRect { left: room, right: room, top: room, bottom: Val::Px(ROOM + UNDER) }, ..node }, Stone::Slab)
}

/// A row of a panel's list: what is chosen of them stands on a dark plate, its words
/// in [`on`]'s colour.
pub fn row(node: Node, chosen: bool) -> impl Bundle {
    (node, Stone::Plate(if chosen { CHOSEN } else { Color::NONE }))
}

/// What a row's words are written in, by whether it is chosen and can be.
pub fn on(chosen: bool, can: bool) -> Color {
    match (chosen, can) {
        (true, true) => ON_CHOSEN,
        (true, false) => ON_CHOSEN.with_alpha(0.55),
        (false, true) => super::lettering::INK,
        (false, false) => FADED,
    }
}

/// A slab in the middle of the window, for a screen that has every key while it is
/// open and so leaves nothing to keep an eye on behind it.
pub fn slab_amid(node: Node) -> impl Bundle {
    let middle = Node { position_type: PositionType::Absolute, left: Val::Percent(50.0), top: Val::Percent(50.0), ..node };
    (slab(middle), UiTransform::from_translation(Val2::percent(-50.0, -50.0)))
}

/// A dark stage sunk in a slab, where a thing is shown.
pub fn stage(node: Node) -> impl Bundle {
    (node, Stone::Ground(None), Outline::new(Val::Px(2.0), Val::ZERO, SUNK))
}

/// What a thing whose stats an attribute leads stands on, and the light behind it.
pub fn of_attribute(attribute: Option<Attribute>) -> (Color, Color) {
    let (base, glow) = match attribute {
        Some(Attribute::Vitality) => ([0x7a, 0x52, 0x24], [0xf0, 0xb0, 0x60]),
        Some(Attribute::Knowledge) => ([0x2f, 0x5a, 0x85], [0x9c, 0xc8, 0xec]),
        Some(Attribute::Power) => ([0x4f, 0x3a, 0x78], [0xc8, 0xa8, 0xf0]),
        Some(Attribute::Technique) => ([0x7a, 0x2e, 0x22], [0xff, 0x8a, 0x6a]),
        Some(Attribute::Talent) => ([0x3f, 0x6a, 0x2e], [0xb8, 0xe0, 0x8a]),
        Some(Attribute::Resolve) => ([0x7a, 0x6a, 0x2a], [0xf6, 0xe0, 0x8a]),
        None => ([0x4a, 0x4a, 0x46], [0xe8, 0xdc, 0xc0]),
    };
    (Color::srgb_u8(base[0], base[1], base[2]), Color::srgb_u8(glow[0], glow[1], glow[2]))
}

/// `Stone` in `stone.wesl`, field for field.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
struct Drawn {
    tint: Vec4,
    glow: Vec4,
    cut: u32,
    share: f32,
    scale: f32,
}

impl Stone {
    fn drawn(self, scale: f32) -> Drawn {
        let light = |colour: Color| colour.to_linear().to_vec4();
        let (cut, tint, glow, share) = match self {
            Stone::Frame(Edge::Plain) => (0, Vec4::ZERO, Vec4::ZERO, 0.0),
            Stone::Frame(Edge::Empty) => (0, Vec4::ZERO, Vec4::ZERO, HOLLOW),
            Stone::Frame(Edge::Of(colour)) => (0, light(colour), Vec4::ZERO, 0.0),
            Stone::Cap => (1, Vec4::ZERO, Vec4::ZERO, 0.0),
            Stone::Slab => (2, Vec4::ZERO, Vec4::ZERO, 0.0),
            Stone::Well => (3, Vec4::ZERO, Vec4::ZERO, 0.0),
            Stone::Ground(attribute) => {
                let (base, glow) = of_attribute(attribute);
                (4, light(base), light(glow), 0.0)
            }
            Stone::Rail { colour, share } => (5, light(colour), Vec4::ZERO, share),
            Stone::Hexagon(colour) => (6, light(colour), Vec4::ZERO, 0.0),
            Stone::Bar { colour, share } => (7, light(colour), Vec4::ZERO, share),
            Stone::Plate(colour) => (8, light(colour), Vec4::ZERO, 0.0),
        };
        Drawn { tint, glow, cut, share, scale }
    }
}

#[derive(AsBindGroup, Asset, Clone, Debug, TypePath)]
pub struct StoneMaterial {
    #[uniform(0)]
    drawn: Drawn,
}

impl UiMaterial for StoneMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/stone.wesl".into()
    }
}

pub struct StonePlugin;

impl Plugin for StonePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(UiMaterialPlugin::<StoneMaterial>::default());
        app.add_systems(PostUpdate, cut.after(bevy::ui::UiSystems::Layout));
    }
}

/// Gives each stone that is new, or has come to be another, the material it is
/// drawn by: a bar its own, since each is filled as it is, and any other the one
/// for all that are as it is. All are drawn at the screen's pixels to one of the
/// interface's, which the cuts are measured in.
fn cut(
    mut commands: Commands,
    stones: Query<(Entity, &Stone, Option<&MaterialNode<StoneMaterial>>), Changed<Stone>>,
    mut materials: ResMut<Assets<StoneMaterial>>,
    mut alike: Local<HashMap<[u32; 10], Handle<StoneMaterial>>>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    ui: Res<UiScale>,
) {
    let scale = window.scale_factor() * ui.0;
    for (ent, stone, had) in &stones {
        let drawn = stone.drawn(scale);
        if let Stone::Rail { .. } | Stone::Bar { .. } = stone {
            match had {
                Some(had) => drop(materials.insert(&had.0, StoneMaterial { drawn })),
                None => drop(commands.entity(ent).insert(MaterialNode(materials.add(StoneMaterial { drawn })))),
            }
            continue;
        }
        let [a, b, c, d] = drawn.tint.to_array().map(f32::to_bits);
        let [e, f, g, h] = drawn.glow.to_array().map(f32::to_bits);
        let material = alike.entry([a, b, c, d, e, f, g, h, drawn.cut, drawn.share.to_bits()]).or_insert_with(|| materials.add(StoneMaterial { drawn }));
        if had.is_none_or(|had| had.0 != *material) {
            commands.entity(ent).insert(MaterialNode(material.clone()));
        }
    }
    let other: Vec<AssetId<StoneMaterial>> = materials.iter().filter(|(_, material)| material.drawn.scale != scale).map(|(id, _)| id).collect();
    for id in other {
        if let Some(mut material) = materials.get_mut(id) {
            material.drawn.scale = scale;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame's stone is a fourteenth of what is within its ink, as the shader
    /// has it, or a picture shows past it or falls short.
    #[test]
    fn a_picture_lies_just_within_its_frame() {
        for side in [56.0, 72.0] {
            let (whole, inset) = framed(side);
            assert!((1.5 + (whole - 3.0) / 14.0 - inset).abs() < 1e-3);
            assert!((whole - 2.0 * inset - side).abs() < 1e-3);
        }
    }
}
