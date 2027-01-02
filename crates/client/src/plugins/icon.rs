//! Items' icons. The assets ship each cut of a piece as a blank, a picture
//! with no colour yet (`icons/<piece>-<cut>.icon.png`): red the light on a
//! pixel, blue the shine over it, green which of the kit's materials it is
//! of, alpha whole or nought. A blank is painted as it loads, in each of
//! its set's colourings, an image to each labelled by its number, so what
//! shows an item loads its icon by [`path`] as it does any other picture.

use bevy::{
    asset::{io::Reader, AssetLoader, LoadContext, RenderAssetUsages},
    ecs::error::BevyError,
    image::{CompressedImageFormats, ImageSampler, ImageType},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use common::kit::{Colouring, MATERIALS};
use common_bevy::components::equipment::{Item, Piece};

/// How many of a blank's pixels a side go to one of the icon's, modelgen's
/// `proof.FINE`: a blank's edges are hard, and are smoothed as it is
/// painted.
const FINE: usize = 3;
/// How far one material's green lies from the next in a blank, modelgen's
/// `proof.STEP`, each in the middle of its own.
const STEP: usize = 32;

/// How a picture is toned, so that a model's and a drawn one's stand together: its
/// light, as a share of the brightest there is on the piece, is mostly one of two
/// tones, parted at `TURN` and not quite sharply, and keeps a little of its own
/// falling off. The darker lies `SHADE` of the way to the lit.
const SHADE: f32 = 0.42;
const TURN: f32 = 0.42;
const SOFT: f32 = 0.05;
const KEPT: f32 = 0.3;
/// What of a piece's texels may be brighter than what its light is a share of: a
/// single glancing facet would have all the rest dark.
const BRIGHTEST: f32 = 0.97;
/// From what shine a glint is seen, and how bright it is: one tone, or none.
const GLINTS: f32 = 0.28;
const GLINT: f32 = 0.5;

/// How much of its colour a texel shows under `light`, a share of the piece's
/// brightest.
fn toned(light: f32) -> f32 {
    let over = ((light - (TURN - SOFT)) / (2.0 * SOFT)).clamp(0.0, 1.0);
    let lit = over * over * (3.0 - 2.0 * over);
    SHADE + (1.0 - SHADE) * ((1.0 - KEPT) * lit + KEPT * light.min(1.0))
}

pub struct IconPlugin;

impl Plugin for IconPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<Icon>().init_asset_loader::<Painter>();
    }
}

/// One cut of a piece. Its images are what is drawn, one to a colouring.
#[derive(Asset, TypePath)]
struct Icon;

/// Where `item`'s icon is loaded from: its cut, painted in its colouring.
pub fn path(item: Item) -> String {
    format!("icons/{}-{}.icon.png#{}", item.piece.name(), item.shape(), item.colouring())
}

#[derive(Default, TypePath)]
struct Painter;

impl AssetLoader for Painter {
    type Asset = Icon;
    type Settings = ();
    type Error = BevyError;

    async fn load(&self, reader: &mut dyn Reader, _: &(), context: &mut LoadContext<'_>) -> Result<Icon, BevyError> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let file = context.path().path().file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let piece = file.rsplit_once('-').and_then(|(piece, _)| Piece::called(piece)).ok_or_else(|| format!("{file} is the icon of no piece"))?;
        let (side, texels) = blank(&bytes)?;
        for (at, icon) in painted(&texels, side, piece.set().colourings).into_iter().enumerate() {
            let side = (side / FINE) as u32;
            let size = Extent3d { width: side, height: side, depth_or_array_layers: 1 };
            context.add_labeled_asset(at.to_string(), Image::new(size, TextureDimension::D2, icon, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD));
        }
        Ok(Icon)
    }

    fn extensions(&self) -> &[&str] {
        &["icon.png"]
    }
}

/// The blank `png` holds: its pixels a side, and their bytes.
fn blank(png: &[u8]) -> Result<(usize, Vec<u8>), BevyError> {
    let image = Image::from_buffer(png, ImageType::Extension("png"), CompressedImageFormats::NONE, false, ImageSampler::Default, RenderAssetUsages::MAIN_WORLD)?;
    let (side, format) = (image.width() as usize, image.texture_descriptor.format);
    if format != TextureFormat::Rgba8Unorm || image.height() as usize != side || side % FINE != 0 {
        return Err(format!("a blank is a square of bytes, {FINE} pixels to each of its icon's, and this is {side} by {} of {format:?}", image.height()).into());
    }
    Ok((side, image.data.unwrap_or_default()))
}

/// The blank `texels`, `side` pixels a side, painted in each of
/// `colourings`: a pixel is its material's colour by its light as it is toned
/// ([`toned`]), and its glint on top.
fn painted(texels: &[u8], side: usize, colourings: &[Colouring]) -> Vec<Vec<u8>> {
    // What falls on each of the icon's pixels, linear: the light by the
    // material it lights, which a colouring is all that is wanting to
    #[derive(Clone, Copy, Default)]
    struct Cell {
        light: [f32; MATERIALS.len()],
        shine: f32,
        whole: f32,
    }
    let linear: [f32; 256] = std::array::from_fn(|byte| Srgba::gamma_function(byte as f32 / 255.0));
    let mut lights: Vec<f32> = texels.chunks_exact(4).filter(|texel| texel[3] > 0).map(|texel| linear[texel[0] as usize]).collect();
    let nth = (BRIGHTEST * lights.len().saturating_sub(1) as f32) as usize;
    let brightest = if lights.is_empty() { 1.0 } else { *lights.select_nth_unstable_by(nth, f32::total_cmp).1 }.max(f32::EPSILON);
    let icon = side / FINE;
    let mut cells = vec![Cell::default(); icon * icon];
    for (at, texel) in texels.chunks_exact(4).enumerate().filter(|(_, texel)| texel[3] > 0) {
        let cell = &mut cells[at / side / FINE * icon + at % side / FINE];
        cell.light[(texel[1] as usize / STEP).min(MATERIALS.len() - 1)] += toned(linear[texel[0] as usize] / brightest);
        cell.shine += if linear[texel[2] as usize] > GLINTS { GLINT } else { 0.0 };
        cell.whole += 1.0;
    }
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    colourings
        .iter()
        .map(|colouring| {
            cells
                .iter()
                .flat_map(|cell| {
                    let shown = |channel: usize| {
                        let lit: f32 = cell.light.iter().zip(colouring).map(|(light, colour)| light * colour[channel]).sum();
                        byte(Srgba::gamma_function_inverse((lit + cell.shine) / cell.whole.max(1.0)))
                    };
                    [shown(0), shown(1), shown(2), byte(cell.whole / (FINE * FINE) as f32)]
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::components::equipment::make;

    /// A face in full light shows its own material's colour, one in none the
    /// same darker, and an edge is as clear as it is empty.
    #[test]
    fn a_blank_is_painted_by_material_and_light() {
        let mut colouring = [[0.0; 3]; MATERIALS.len()];
        colouring[1] = [1.0, 0.0, 0.0];
        colouring[2] = [0.0, 1.0, 0.0];
        let texel = |material: usize, light: u8| [light, (material * STEP + STEP / 2) as u8, 0, 255];
        // Two of the icon's pixels a side, each of one kind of texel
        let of = [texel(1, 255), texel(2, 255), texel(1, 0), [0; 4]];
        let side = 2 * FINE;
        let mut texels: Vec<u8> = (0..side * side).flat_map(|at| of[at / side / FINE * 2 + at % side / FINE]).collect();
        let icon = &painted(&texels, side, &[colouring])[0];
        let shaded = (Srgba::gamma_function_inverse(SHADE) * 255.0).round() as u8;
        assert_eq!(icon.chunks_exact(4).collect::<Vec<_>>(), [[255, 0, 0, 255], [0, 255, 0, 255], [shaded, 0, 0, 255], [0, 0, 0, 0]]);
        texels[..4].fill(0);
        let edge = &painted(&texels, side, &[colouring])[0][..4];
        assert_eq!(edge[..3], [255, 0, 0], "an edge keeps its colour");
        assert!((1..255).contains(&edge[3]), "and is part clear");
    }

    /// An item's icon loads by its path, painted, and not as the picture
    /// its extension would have it be.
    #[test]
    fn an_icon_loads_painted() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin { file_path: crate::ASSETS.to_string_lossy().into_owned(), ..default() }, ImagePlugin::default(), IconPlugin));
        app.finish();
        app.cleanup();
        let handles: Vec<Handle<Image>> = [make(0, 0), make(1, 3), make(2, 7)].map(|seed| app.world().resource::<AssetServer>().load(path(Item::of(Piece::named("acolyte-robe"), seed)))).into();
        let begun = std::time::Instant::now();
        while !handles.iter().all(|handle| app.world().resource::<AssetServer>().is_loaded(handle)) {
            assert!(begun.elapsed().as_secs() < 30, "the icons never load");
            app.update();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        app.update();
        let images = app.world().resource::<Assets<Image>>();
        for handle in &handles {
            let image = images.get(handle).expect("a loaded icon is an image");
            assert_eq!((image.width(), image.height(), image.texture_descriptor.format), (128, 128, TextureFormat::Rgba8UnormSrgb));
        }
    }

    /// Every item the game can show has its cut's blank among the assets,
    /// and every pixel of it is of a material there is.
    #[test]
    fn every_cut_of_every_item_has_a_blank() {
        for piece in Piece::all().filter(|piece| piece.set().kind.is_item()) {
            let cuts: std::collections::BTreeSet<String> = (0..piece.cuts()).map(|cut| path(Item::of(piece, make(cut, 0)))).collect();
            for path in cuts {
                let file = path.split('#').next().unwrap();
                let bytes = std::fs::read(crate::ASSETS.join(file)).unwrap_or_else(|error| panic!("{file}: {error}"));
                let (_, texels) = blank(&bytes).unwrap_or_else(|error| panic!("{file}: {error}"));
                assert!(texels.chunks_exact(4).any(|texel| texel[3] > 0), "{file} is empty");
                assert!(texels.chunks_exact(4).all(|texel| texel[3] == 0 || (texel[1] as usize) < STEP * MATERIALS.len()), "{file} names a material the kit has not");
            }
        }
    }
}
