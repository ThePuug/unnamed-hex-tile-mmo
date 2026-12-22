//! The canopy's parts as the terrain's material binds them: one bare
//! layer, since nothing drawn wears a canopy. Unbuilt: the far ground
//! wearing what stands on it.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension};

/// The tag of a region with no layer; the shaders draw its canopy bare.
pub const NO_LAYER: u32 = u32::MAX;

pub struct CanopyPartsPlugin;

impl Plugin for CanopyPartsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CanopyParts>();
    }
}

/// The one bare layer every terrain material binds.
#[derive(Resource)]
pub struct CanopyParts(pub Handle<Image>);

impl FromWorld for CanopyParts {
    fn from_world(world: &mut World) -> Self {
        let size = Extent3d { width: 1, height: 1, depth_or_array_layers: 1 };
        let mut image = Image::new_fill(size, TextureDimension::D2, &0u16.to_le_bytes(), TextureFormat::R16Uint, RenderAssetUsages::RENDER_WORLD);
        image.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..default() });
        Self(world.resource_mut::<Assets<Image>>().add(image))
    }
}
