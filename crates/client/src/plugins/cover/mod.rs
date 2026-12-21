//! The cover drawn: each tile's trees, bushes and stumps at its sites,
//! and its boulders and piles in its slots, as instances of a kind's
//! model. A mesh region says what it stands, as its [`draw::RegionCover`],
//! in its own frame, and each stand — one entity of its own for each
//! model — gathers every region's instances into one instance buffer
//! (`draw`), so a region going or re-basing takes its instances with it
//! and the stand stays. A kind's GLB carries its variations as its
//! meshes; each is merged once into one mesh coloured by its materials.

pub mod draw;
pub mod fire;
pub mod outline;
pub mod sparkle;

use std::collections::HashMap;
use std::sync::Arc;

use bevy::asset::RecursiveDependencyLoadState;
use bevy::gltf::{Gltf, GltfMesh, GltfNode};
use bevy::prelude::*;
use bevy_mesh::{Indices, VertexAttributeValues};
use serde::Deserialize;
use common::{Content, TILE_SLOTS};
use common_bevy::geometry::{boulder_center, flat_top_tile_center, slot_center};
use common_bevy::surface::height_y;
use common_bevy::summary_mesh::MeshRegionKey;

/// What stands on the ground and is drawn: what grows at a site or the
/// stump a felled tree left there, a boulder in a slot, or a pile a player
/// left there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Pine,
    Deciduous,
    Brush,
    Reed,
    Boulder,
    PineStump,
    DeciduousStump,
    Pile(common::Material),
    /// A piece lying on the ground, whichever it is
    Bundle,
    /// A den's pieces: the model `common::den::MODELS` holds at this
    /// index, active or cleared, one variation to each of its meshes
    Den(u8, bool),
    /// A hearth a player built, of this stone
    Hearth(common::Material),
    /// What a hub's settlers raised, or are raising at this stage of it
    /// from 1; none is raised
    Raised(common::building::Fixture, u8),
    /// A blockade a player built, whatever its wood: stakes bristling
    /// every way, which a wall's do not
    Blockade,
}

impl From<Content> for Kind {
    fn from(content: Content) -> Kind {
        match content {
            Content::Pine => Kind::Pine,
            Content::Deciduous => Kind::Deciduous,
            Content::PineStump => Kind::PineStump,
            Content::DeciduousStump => Kind::DeciduousStump,
            Content::Reed => Kind::Reed,
            _ => Kind::Brush,
        }
    }
}

impl Kind {
    /// The pile `content` draws as.
    fn pile(content: Content) -> Option<Kind> {
        match content {
            Content::Pile(of) => Some(Kind::Pile(of)),
            Content::Bundle => Some(Kind::Bundle),
            _ => None,
        }
    }

    fn is_pile(self) -> bool {
        matches!(self, Kind::Pile(_) | Kind::Bundle)
    }

    /// The tree a stump is the base of: it is built at that tree's scale,
    /// so it is drawn at the scale that tree was.
    fn felled(self) -> Option<Kind> {
        match self {
            Kind::PineStump => Some(Kind::Pine),
            Kind::DeciduousStump => Some(Kind::Deciduous),
            _ => None,
        }
    }
}

/// The model each kind is drawn with: one GLB for each tree and the
/// boulder, three for brush, each carrying its variations as its meshes.
const MODELS: &[(Kind, &str)] = &[
    (Kind::Pine, "models/pine-tree.glb"),
    (Kind::Deciduous, "models/deciduous-tree.glb"),
    (Kind::Brush, "models/scrub-mound.glb"),
    (Kind::Brush, "models/scrub-broom.glb"),
    (Kind::Brush, "models/scrub-sprawl.glb"),
    (Kind::Reed, "models/reed.glb"),
    (Kind::Boulder, "models/boulder.glb"),
    (Kind::PineStump, "models/pine-stump.glb"),
    (Kind::DeciduousStump, "models/deciduous-stump.glb"),
    (Kind::Pile(common::Material::Softwood), "models/log-pile-softwood.glb"),
    (Kind::Pile(common::Material::Hardwood), "models/log-pile-hardwood.glb"),
    (Kind::Pile(common::Material::Sandstone), "models/stone-pile-sandstone.glb"),
    (Kind::Pile(common::Material::Limestone), "models/stone-pile-limestone.glb"),
    (Kind::Pile(common::Material::Basement), "models/stone-pile-basement.glb"),
    (Kind::Pile(common::Material::Hide), "models/hide-pile.glb"),
    (Kind::Pile(common::Material::Fibre), "models/fibre-pile.glb"),
    (Kind::Bundle, "models/bundle.glb"),
    (Kind::Blockade, "models/blockade.glb"),
];

/// The yaw a model is drawn at to face `toward`, a place in
/// `common::cover::FACINGS`: its front, the GLB's -z, turned to lie
/// along that step over the grid. An instance's turn runs the other way
/// about the vertical from a rotation about +y.
fn facing_yaw(toward: usize) -> f32 {
    let (q, r) = common::cover::FACINGS[toward];
    let (x, z) = flat_top_tile_center(q, r, 1.0);
    -(-x).atan2(-z)
}

/// The yaw a model on more tiles than one is drawn at, turned `turn`
/// sixths of a turn (`common::building::turned`): the way that lays the
/// tiles it was built on over the ones it stands on. An instance's turn
/// runs the other way about the vertical from a rotation about +y.
fn turn_yaw(turn: u8) -> f32 {
    let along = |(q, r): (i32, i32)| {
        let (x, z) = flat_top_tile_center(q, r, 1.0);
        z.atan2(x)
    };
    along(common::building::turned((1, 0), turn)) - along((1, 0))
}

/// What a construct is drawn as: a hearth in its stone, and a blockade
/// as one whatever its wood.
pub(crate) fn built(construct: common::building::Construct) -> Kind {
    match construct.kind {
        common::building::Kind::Hearth => Kind::Hearth(construct.of),
        common::building::Kind::Blockade => Kind::Blockade,
    }
}

/// Where each hearth's GLB is: `models/hearth-<material>.glb`.
fn hearth_models() -> impl Iterator<Item = (Kind, String)> {
    common::building::Construct::all().filter_map(|construct| match built(construct) {
        kind @ Kind::Hearth(of) => Some((kind, format!("models/hearth-{}.glb", of.stem()))),
        _ => None,
    })
}

/// The stage a hitching post is drawn at while its horse is away.
const POST_EMPTY: u8 = common::building::STAGES + 1;

/// Where each fixture's GLB is: `models/<stem>.glb`, and
/// `-raising-<stage>` for one being raised; and the hitching post's with
/// no horse at it.
fn fixture_models() -> impl Iterator<Item = (Kind, String)> {
    let post = common::building::Fixture::Post;
    let stages = common::building::Fixture::ALL.into_iter().flat_map(|fixture| {
        (0..=common::building::STAGES).map(move |stage| {
            let stem = fixture.stem();
            (Kind::Raised(fixture, stage), if stage == 0 { format!("models/{stem}.glb") } else { format!("models/{stem}-raising-{stage}.glb") })
        })
    });
    stages.chain(std::iter::once((Kind::Raised(post, POST_EMPTY), format!("models/{}-empty.glb", post.stem()))))
}

/// Where each den model's GLB is: `models/den-<stem>-<state>.glb`.
fn den_models() -> impl Iterator<Item = (Kind, String)> {
    common::den::MODELS.iter().enumerate().flat_map(|(i, model)| {
        [false, true].map(|cleared| (Kind::Den(i as u8, cleared), format!("models/den-{}-{}.glb", model.stem, if cleared { "cleared" } else { "active" })))
    })
}

/// The least a bush stands, as a share of its model.
pub const BRUSH_SMALL: f32 = 0.6;

/// How far past the ring a region of tiles keeps its models: its own
/// half-width and a margin, so a region astride the ring carries them
/// and none flickers at its edge.
const RING_MARGIN: f32 = 40.0;

/// The trees a tile stands, bushes and reeds aside.
pub fn trees_on(map: &common_bevy::resources::map::Map, q: i32, r: i32) -> usize {
    map.cover_at(q, r).filled().filter(|&(_, s)| matches!(s, Content::Pine | Content::Deciduous)).count()
}

/// Whether a tree stands on this tile or any of the six around it,
/// bushes and reeds aside: the camera closes in over the shoulder there, since a
/// boom at its length would stand among the crowns.
pub fn among_trees(map: &common_bevy::resources::map::Map, q: i32, r: i32) -> bool {
    trees_on(map, q, r) > 0 || qrz::DIRECTIONS.iter().any(|d| trees_on(map, q + d.q, r + d.r) > 0)
}

/// One variation of a kind: its mesh in the tree's own frame, foot at the
/// origin, up +y, the GLB's units the world's, and its height there; and
/// its model's cards, where the model shipped them, with which seed of
/// the model it is, the layer its pictures start at.
pub struct Variation {
    pub mesh: Handle<Mesh>,
    pub height: f32,
    /// Its footprint across, and the mean of its colour over its vertices:
    /// what the far ground wears for it.
    pub width: f32,
    pub color: Vec3,
    pub cards: Option<Arc<draw::Cards>>,
    pub seed: u32,
    /// Where its glowing faces are, in its own frame: the middle of them
    /// across and their top. None where nothing of it glows.
    pub glow: Option<Vec3>,
}

/// Every variation of every kind, and the quad every card is drawn on.
#[derive(Default)]
pub struct Kit {
    kinds: HashMap<Kind, Vec<Variation>>,
    quad: Handle<Mesh>,
}

/// What a model declares of its cards in its first node's extras, as
/// modelgen writes it: the texture array's path, and each view's
/// elevation in degrees and frame in world units, the side then the top.
#[derive(Deserialize)]
struct CardExtras {
    card: CardDecl,
}

#[derive(Deserialize)]
struct CardDecl {
    texture: String,
    views: Vec<CardViewDecl>,
}

#[derive(Deserialize)]
struct CardViewDecl {
    elevation: f32,
    width: f32,
    height: f32,
}

impl CardDecl {
    fn parse(extras: &str) -> Option<CardDecl> {
        serde_json::from_str::<CardExtras>(extras).ok().map(|e| e.card)
    }

    fn cards(&self, asset_server: &AssetServer) -> Option<draw::Cards> {
        let view = |d: &CardViewDecl| draw::CardView { width: d.width, height: d.height, elevation: d.elevation.to_radians() };
        let [side, top] = self.views.as_slice() else { return None };
        // Trilinear, so a card crossing a level does not step, and
        // clamped, since a picture has an edge and no repeat.
        let texture = asset_server
            .load_builder()
            .with_settings(|s: &mut bevy::image::ImageLoaderSettings| {
                s.sampler = bevy::image::ImageSampler::Descriptor(bevy::image::ImageSamplerDescriptor::linear());
            })
            .load(self.texture.clone());
        Some(draw::Cards { texture, side: view(side), top: view(top) })
    }
}

/// The quad a card is drawn on: a unit wide about its foot and a unit
/// tall from it, the picture's top at its top.
fn card_quad() -> Mesh {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::PrimitiveTopology;
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[-0.5, 0.0, 0.0], [0.5, 0.0, 0.0], [0.5, 1.0, 0.0], [-0.5, 1.0, 0.0]])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]])
        .with_inserted_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]))
}

impl Kit {
    pub fn of(&self, kind: Kind) -> &[Variation] {
        self.kinds.get(&kind).map_or(&[], |v| v.as_slice())
    }

    /// The scale variation `k` of `kind` stands at, `growth` of the way
    /// grown: a stump at the scale its tree's same variation stood.
    fn drawn_scale(&self, kind: Kind, k: usize, growth: f32) -> f32 {
        let (as_kind, variations) = match kind.felled() {
            Some(tree) if !self.of(tree).is_empty() => (tree, self.of(tree)),
            _ => (kind, self.of(kind)),
        };
        Kit::scale(as_kind, variations[k % variations.len()].height, growth)
    }

    /// The scale a tree `growth` of the way grown is drawn at: a tree from
    /// the sapling's height toward `common::cover::GROWN` times its model's,
    /// a bush from
    /// [`BRUSH_SMALL`] of its model toward the whole, a boulder from
    /// `common::cover::BOULDER_SMALL` toward `BOULDER_LARGE`.
    pub fn scale(kind: Kind, model_height: f32, growth: f32) -> f32 {
        let growth = growth.clamp(0.0, 1.0);
        match kind {
            Kind::Den(..) | Kind::Hearth(..) | Kind::Raised(..) => 1.0,
            _ if kind.is_pile() => 1.0,
            Kind::Brush | Kind::Reed => BRUSH_SMALL + (1.0 - BRUSH_SMALL) * growth,
            Kind::Boulder => common::cover::boulder_scale(growth),
            _ => common::cover::tree_scale(model_height, growth),
        }
    }
}

/// What the keys will act on (`systems::aim`), which the cover draws lit
/// through and outlined (`outline`); none while nothing is in reach.
#[derive(Resource, Clone, Copy, Default, PartialEq, bevy::render::extract_resource::ExtractResource)]
#[extract_app(bevy::render::RenderApp)]
pub struct Marked(pub Option<Mark>);

/// A thing marked: its foot, in rendered coordinates, and the tile it
/// stands on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub foot: Vec3,
    pub tile: qrz::Qrz,
}

/// The kit, present once every model has loaded.
#[derive(Resource)]
pub struct CoverKit {
    pub kit: Arc<Kit>,
}

#[derive(Resource)]
struct Loading(Vec<(Kind, Handle<Gltf>)>);

/// A tree, bush, stump, boulder, pile or den's piece to draw: where it
/// stands from its region's origin, its turn, how far it has grown, and
/// which model.
#[derive(Clone, Copy, Debug)]
pub struct CoverInstance {
    pub translation: Vec3,
    pub yaw: f32,
    /// What turns it from upright onto the ground after its turn: a lying
    /// den's piece's, to the ground's slope; every other's none.
    pub tilt: Quat,
    pub growth: f32,
    pub kind: Kind,
    pub variation: u32,
    /// Whether it stands for a crag past the tiles, drawn in the far band.
    pub far: bool,
}

/// What the cover costs to draw: the stands drawing and the instances
/// in them, models and cards apart. A stand is one call a pass however
/// many regions its instances stand in, so the two numbers say which of the two a
/// frame is paying for.
#[cfg(feature = "admin")]
#[derive(Resource, Default)]
pub struct CoverDraws {
    pub models: u32,
    pub model_instances: u32,
    pub cards: u32,
    pub card_instances: u32,
}

#[cfg(feature = "admin")]
fn count_draws(mut draws: ResMut<CoverDraws>, models: Query<&draw::ModelStand>, cards: Query<&draw::CardStand>) {
    use draw::Stand;
    *draws = CoverDraws::default();
    let standing = |stand: &draw::StandDraw| stand.ranges.iter().map(|r| r.count).sum::<u32>();
    for stand in models.iter().filter(|s| s.draw().buffer.is_some()) {
        draws.models += 1;
        draws.model_instances += standing(stand.draw());
    }
    for stand in cards.iter().filter(|s| s.draw().buffer.is_some()) {
        draws.cards += 1;
        draws.card_instances += standing(stand.draw());
    }
}

pub struct CoverPlugin;

impl Plugin for CoverPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((draw::CoverDrawPlugin, outline::OutlinePlugin));
        #[cfg(feature = "admin")]
        {
            app.init_resource::<CoverDraws>();
            app.add_systems(Update, count_draws);
        }
        app.add_systems(Startup, begin_loading);
        app.add_systems(Update, draw::update_stands);
        app.add_systems(Update, (fire::kindle.run_if(resource_exists::<CoverKit>), fire::flicker).chain());
        app.add_systems(Startup, sparkle::setup);
        app.add_systems(Update, (sparkle::scatter.run_if(resource_exists::<CoverKit>), sparkle::twinkle).chain());
        app.add_systems(Update, load_kit.run_if(resource_exists::<Loading>));
        app.add_systems(Update, dress_far_ground.run_if(resource_added::<CoverKit>));
        app.add_systems(
            Update,
            update_cover
                .run_if(resource_exists::<CoverKit>)
                .after(crate::systems::world::poll_summary_meshes),
        );
    }
}

/// The growth a crown on the far ground stands for: a tree well along,
/// as most are.
const CROWN_GROWTH: f32 = 0.75;

/// Once the kit is up, the far ground wears each kind as its models
/// look: the mean of their colour over every vertex, and the width a
/// grown crown of the kind's first variation stands, so the canopy past
/// the cards is the colour of the trees before them. A kind with no
/// model is colourless and never drawn there.
fn dress_far_ground(
    kit: Res<CoverKit>,
    mut terrain_material: ResMut<crate::resources::TerrainMaterial>,
    mut materials: ResMut<Assets<crate::resources::TerrainMaterialAsset>>,
) {
    use crate::resources::KindLook;
    let of = |kind: Kind| -> KindLook {
        let variations = kit.kit.of(kind);
        let Some(first) = variations.first() else { return KindLook { color: Vec3::ZERO, width: 0.0 } };
        let color = variations.iter().map(|v| v.color).sum::<Vec3>() / variations.len() as f32;
        let scale = Kit::scale(kind, first.height, CROWN_GROWTH);
        KindLook { color, width: first.width * scale }
    };
    terrain_material.set_kinds([of(Kind::Pine), of(Kind::Deciduous), of(Kind::Brush)], &mut materials);
}

fn begin_loading(mut commands: Commands, asset_server: Res<AssetServer>) {
    let handles = MODELS
        .iter()
        .map(|(kind, path)| (*kind, asset_server.load::<Gltf>(*path)))
        .chain(den_models().chain(hearth_models()).chain(fixture_models()).map(|(kind, path)| (kind, asset_server.load::<Gltf>(path))))
        .collect();
    commands.insert_resource(Loading(handles));
}

/// Once every model and everything under it has loaded, or failed, merge
/// each variation's primitives into one mesh and publish the kit. A model
/// that failed leaves its kind with no mesh and a warning; regions built
/// before the kit is ready get their cover when it is.
fn load_kit(
    mut commands: Commands,
    loading: Res<Loading>,
    asset_server: Res<AssetServer>,
    gltfs: Res<Assets<Gltf>>,
    gltf_meshes: Res<Assets<GltfMesh>>,
    gltf_nodes: Res<Assets<GltfNode>>,
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Res<Assets<bevy::gltf::GltfMaterial>>,
) {
    for (_, handle) in &loading.0 {
        match asset_server.recursive_dependency_load_state(handle.id()) {
            RecursiveDependencyLoadState::Loaded | RecursiveDependencyLoadState::Failed(_) => {}
            _ => return,
        }
    }
    let mut kit = Kit { quad: meshes.add(card_quad()), ..default() };
    for (kind, handle) in &loading.0 {
        let Some(gltf) = gltfs.get(handle) else {
            warn!("model for {kind:?} did not load; its kind is drawn as nothing");
            continue;
        };
        // The model's cards, declared on its first node; a model without
        // them is drawn as nothing past the models' reach.
        let cards = gltf
            .nodes
            .first()
            .and_then(|n| gltf_nodes.get(n))
            .and_then(|n| n.extras.as_ref())
            .and_then(|e| CardDecl::parse(&e.value))
            .and_then(|d| d.cards(&asset_server))
            .map(Arc::new);
        if cards.is_none() && !matches!(kind, Kind::Den(..)) {
            info!("model for {kind:?} ships no cards; nothing of it stands past the models' reach");
        }
        for (seed, mesh_handle) in gltf.meshes.iter().enumerate() {
            let Some(gm) = gltf_meshes.get(mesh_handle) else { continue };
            let merged = merge(gm, &meshes, &materials);
            let (height, width) = match merged.attribute(Mesh::ATTRIBUTE_POSITION) {
                Some(VertexAttributeValues::Float32x3(p)) => {
                    let across = |i: usize| p.iter().map(|v| v[i]).fold(f32::MIN, f32::max) - p.iter().map(|v| v[i]).fold(f32::MAX, f32::min);
                    (p.iter().map(|v| v[1]).fold(0.0, f32::max), across(0).max(across(2)))
                }
                _ => (0.0, 0.0),
            };
            let color = surface_color(&merged);
            let glow = glowing(&merged);
            let variation = Variation { mesh: meshes.add(merged), height, width, color, cards: cards.clone(), seed: seed as u32, glow };
            kit.kinds.entry(*kind).or_default().push(variation);
        }
    }
    info!(
        "cover kit: {} pine, {} deciduous, {} brush, {} boulder, {} stump, {} pile variations",
        kit.of(Kind::Pine).len(),
        kit.of(Kind::Deciduous).len(),
        kit.of(Kind::Brush).len(),
        kit.of(Kind::Boulder).len(),
        kit.of(Kind::PineStump).len() + kit.of(Kind::DeciduousStump).len(),
        kit.kinds.iter().filter(|(k, _)| k.is_pile()).map(|(_, v)| v.len()).sum::<usize>()
    );
    commands.insert_resource(CoverKit { kit: Arc::new(kit) });
    commands.remove_resource::<Loading>();
}

/// What a stand of this model reads as from far off: the mean of its own
/// colour over its surface, weighted by area. A mean over the vertices
/// counts a trunk's rings as heavily as a crown's faces, and comes out
/// the bark's colour as much as the leaves'.
fn surface_color(mesh: &Mesh) -> Vec3 {
    let (Some(VertexAttributeValues::Float32x3(p)), Some(VertexAttributeValues::Float32x4(c)), Some(Indices::U32(idx))) =
        (mesh.attribute(Mesh::ATTRIBUTE_POSITION), mesh.attribute(Mesh::ATTRIBUTE_COLOR), mesh.indices())
    else {
        return Vec3::ZERO;
    };
    let mut sum = Vec3::ZERO;
    let mut area = 0.0f32;
    for face in idx.chunks_exact(3) {
        let [a, b, d] = [face[0] as usize, face[1] as usize, face[2] as usize];
        let (pa, pb, pd) = (Vec3::from(p[a]), Vec3::from(p[b]), Vec3::from(p[d]));
        let face_area = (pb - pa).cross(pd - pa).length() * 0.5;
        let face_color = [a, b, d].iter().map(|&i| Vec3::new(c[i][0], c[i][1], c[i][2])).sum::<Vec3>() / 3.0;
        sum += face_color * face_area;
        area += face_area;
    }
    if area > 0.0 {
        sum / area
    } else {
        Vec3::ZERO
    }
}

/// Where a merged mesh's glowing faces are: the middle of their box across
/// and its top.
fn glowing(mesh: &Mesh) -> Option<Vec3> {
    let (Some(VertexAttributeValues::Float32x3(p)), Some(VertexAttributeValues::Float32x4(c))) =
        (mesh.attribute(Mesh::ATTRIBUTE_POSITION), mesh.attribute(Mesh::ATTRIBUTE_COLOR))
    else {
        return None;
    };
    let lit = || p.iter().zip(c).filter(|(_, c)| c[3] > 1.0).map(|(p, _)| Vec3::from(*p));
    let (lo, hi) = lit().fold(None, |b: Option<(Vec3, Vec3)>, p| Some(b.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p)))))?;
    Some(Vec3::new((lo.x + hi.x) / 2.0, hi.y, (lo.z + hi.z) / 2.0))
}

/// One variation's primitives as one mesh, each vertex coloured by its
/// primitive's material, so one white material draws the whole tree. The
/// colour's last component is one and how strongly the material glows, as
/// its emission declares: the shader lights a glowing face in its own
/// colour whatever light falls on it.
fn merge(gm: &GltfMesh, meshes: &Assets<Mesh>, materials: &Assets<bevy::gltf::GltfMaterial>) -> Mesh {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::PrimitiveTopology;

    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut colors: Vec<[f32; 4]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    for prim in &gm.primitives {
        let Some(mesh) = meshes.get(&prim.mesh) else { continue };
        let Some(VertexAttributeValues::Float32x3(p)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { continue };
        let material = prim.material.as_ref().and_then(|m| materials.get(m));
        let color = material.map_or(LinearRgba::WHITE, |m| m.base_color.to_linear());
        let glow = material.map_or(0.0, |m| m.emissive.to_vec3().max_element());
        let base = positions.len() as u32;
        positions.extend_from_slice(p);
        match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
            Some(VertexAttributeValues::Float32x3(n)) => normals.extend_from_slice(n),
            _ => normals.extend(p.iter().map(|_| [0.0, 1.0, 0.0])),
        }
        colors.extend(p.iter().map(|_| [color.red, color.green, color.blue, 1.0 + glow]));
        match mesh.indices() {
            Some(Indices::U16(v)) => indices.extend(v.iter().map(|&i| base + i as u32)),
            Some(Indices::U32(v)) => indices.extend(v.iter().map(|&i| base + i)),
            None => indices.extend((0..p.len() as u32).map(|i| base + i)),
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_indices(Indices::U32(indices))
}

/// One thing a tile stands: where, in xz from the centre of the tile it
/// is measured from, its turn, how far it has grown, and which model.
#[derive(Clone, Copy, Debug)]
pub struct Stood {
    pub at: Vec2,
    pub yaw: f32,
    pub growth: f32,
    pub kind: Kind,
    pub variation: u32,
}

/// Everything the tile `(q, r)` with `cover` stands, each handed to
/// `stand` with its place measured from the centre of tile `from`: what
/// grows at each site and each stump, each pile and boulder in its slot,
/// and the construct or fixture on its centre. The one rule for what a
/// tile's cover is drawn as, whoever draws it.
pub fn standing_on(cover: common::Cover, (q, r): (i32, i32), from: (i32, i32), mut stand: impl FnMut(Stood)) {
    let (dq, dr) = (q - from.0, r - from.1);
    for (k, slot) in cover.filled().chain(cover.stumps()) {
        let sway = common::sway(q, r, k);
        stand(Stood { at: slot_center(dq, dr, k, &sway).into(), yaw: sway.yaw as f32, growth: sway.growth as f32, kind: slot.into(), variation: sway.variation });
    }
    // A pile lies in its slot as its model stands, turned and placed
    // by the slot's own sway as a boulder's.
    for k in 0..TILE_SLOTS as usize {
        let Some(kind) = Kind::pile(cover.content(k)) else { continue };
        let sway = common::boulder_sway(q, r, k);
        stand(Stood { at: boulder_center(dq, dr, k, &sway).into(), yaw: sway.yaw as f32, growth: 1.0, kind, variation: sway.variation });
    }
    for k in cover.boulders() {
        let sway = common::boulder_sway(q, r, k);
        stand(Stood { at: boulder_center(dq, dr, k, &sway).into(), yaw: sway.yaw as f32, growth: common::cover::boulder_growth(cover, q, r, k), kind: Kind::Boulder, variation: sway.variation });
    }
    let centre = Vec2::from(flat_top_tile_center(dq, dr, 1.0));
    // A construct stands square on its tile's centre, its corners
    // the tile's, so a run of blockades meets edge to edge.
    if let Some(construct) = common::building::standing(cover) {
        stand(Stood { at: centre, yaw: 0.0, growth: 1.0, kind: built(construct), variation: 0 });
    }
    // A fixture stands on its tile's centre as a construct does,
    // turned as its cover says: the stakes to face out of their hub,
    // any other to lie on its tiles and open on its front
    let raised = common::building::fixture(cover).map(|fixture| (fixture, 0));
    let empty = common::building::emptied_post(cover).then_some((common::building::Fixture::Post, POST_EMPTY));
    if let Some((fixture, stage)) = raised.or_else(|| common::building::rising(cover)).or(empty) {
        let yaw = if fixture == common::building::Fixture::Stakes {
            cover.facing().map_or(0.0, facing_yaw)
        } else {
            turn_yaw(common::building::turn(cover))
        };
        // Which of its seeds stands on a tile is the tile's to say, as where that one is entered is
        stand(Stood { at: centre, yaw, growth: 1.0, kind: Kind::Raised(fixture, stage), variation: common::building::variation((q, r)) });
    }
}

/// The cover of a mesh region at level `radius`, from the map's covers:
/// one instance per filled site, stump, pile and boulder slot of every
/// tile the region's cells cover, standing on the level's drawn surface
/// at its slot, from the region's origin tile; and among the tiles
/// themselves, what lies on a tile under the ground, on that tile's own
/// floor. The same covers at every level the map reaches, so a tree is
/// the same tree on both sides of a band edge and the edge hands one
/// drawing of the cover to the other. Reads the map's covers and the
/// level's heights and nothing else, so it runs where the ground is
/// built; a tile not yet streamed in stands nothing, and a tree at the
/// rim, where a corner's cell is not there yet, stands at its cell's
/// own height.
pub fn place_cover(
    radius: u32,
    region_key: MeshRegionKey,
    map: &common_bevy::resources::map::Map,
    height: &dyn Fn(i32, i32) -> Option<common::grid::Ground>,
) -> Vec<CoverInstance> {
    let lattice = common_bevy::summary::summary_lattice(radius);
    let region_lat = common_bevy::summary::mesh_region_lattice();
    let origin = region_key.origin();
    let mut surface = common_bevy::summary_mesh::LevelSurface::new(radius, origin, height);
    let mut out = Vec::new();
    for cell in region_lat.tiles_in_cell((region_key.mn, region_key.mm)) {
        let Some(cell_z) = height(cell.0, cell.1) else { continue };
        for (q, r) in lattice.tiles_covered(cell) {
            let mut stand = |stood: Stood, y: f32| {
                out.push(CoverInstance {
                    translation: Vec3::new(stood.at.x, y, stood.at.y),
                    yaw: stood.yaw,
                    tilt: Quat::IDENTITY,
                    growth: stood.growth,
                    kind: stood.kind,
                    variation: stood.variation,
                    far: false,
                });
            };
            let cover = map.cover_at(q, r);
            if !cover.is_empty() {
                standing_on(cover, (q, r), (origin.q, origin.r), |stood| {
                    let y = surface.at(stood.at).map_or(height_y(cell_z.above(0)), |(y, _)| y);
                    stand(stood, y);
                });
            }
            if radius > 0 {
                continue;
            }
            // What lies under rock stands at its floor's own height: the
            // surface here is the open ground's.
            for floor in map.column(q, r).into_iter().skip(1) {
                let y = height_y(map.ground_of(floor).above(0));
                standing_on(map.cover_on(floor), (q, r), (origin.q, origin.r), |stood| stand(stood, y));
            }
        }
    }
    out
}

/// How much larger a far crag's blocks stand, and how much wider its slots
/// lie, than a tile's: a summary past the tiles is one tile of rock seen
/// from far off, a few blocks a landmark's size where the tiles would
/// stand a hundred stones too small to see.
pub const FAR_BLOCK: f32 = 3.0;

/// The crags a mesh region at level `radius` stands past the tiles, from
/// its summaries' outcrops: each summary a tile [`FAR_BLOCK`] times the
/// size, its seven slots each holding a block by its own draw against the
/// square root of the share of rock the summary read, so a thin reading
/// still stands a few, and the centre always one. Each stands in the far
/// band.
pub fn place_crags(
    radius: u32,
    region_key: MeshRegionKey,
    outcrop: &dyn Fn(i32, i32) -> Option<common::Outcrop>,
    height: &dyn Fn(i32, i32) -> Option<common::grid::Ground>,
) -> Vec<CoverInstance> {
    let lattice = common_bevy::summary::summary_lattice(radius);
    let region_lat = common_bevy::summary::mesh_region_lattice();
    let origin = region_key.origin();
    let mut surface = common_bevy::summary_mesh::LevelSurface::new(radius, origin, height);
    let mut out = Vec::new();
    for cell in region_lat.tiles_in_cell((region_key.mn, region_key.mm)) {
        let Some(rock) = outcrop(cell.0, cell.1).filter(|o| !o.is_empty()) else { continue };
        let Some(cell_z) = height(cell.0, cell.1) else { continue };
        let share = rock.density();
        let (sq, sr) = cell;
        let (cq, cr) = lattice.cell_center(cell);
        let (cx, cz) = flat_top_tile_center(cq - origin.q, cr - origin.r, 1.0);
        for k in 0..TILE_SLOTS as usize {
            if k != 0 && common::boulder_draw(sq, sr, k) >= share.sqrt() {
                continue;
            }
            let sway = common::boulder_sway(sq, sr, k);
            let (dx, dz) = boulder_center(0, 0, k, &sway);
            let (x, z) = (cx + dx * FAR_BLOCK, cz + dz * FAR_BLOCK);
            let y = surface.at(Vec2::new(x, z)).map_or(height_y(cell_z.above(0)), |(y, _)| y);
            out.push(CoverInstance {
                translation: Vec3::new(x, y, z),
                yaw: sway.yaw as f32,
                tilt: Quat::IDENTITY,
                growth: sway.growth as f32 * share.sqrt() as f32,
                kind: Kind::Boulder,
                variation: sway.variation,
                far: true,
            });
        }
    }
    out
}

/// The dens a mesh region at level `radius` stands: each piece whose origin
/// lies in a tile the region's cells cover, on the level's drawn surface at
/// its origin, from the region's origin tile, turned with its den; a lying piece
/// tipped onto that surface's slope there, a standing one upright. A piece
/// whose ground is not there yet stands nowhere.
pub fn place_dens(
    radius: u32,
    region_key: MeshRegionKey,
    dens: &HashMap<qrz::Qrz, common_bevy::den::DenLook>,
    map: &common_bevy::resources::map::Map,
    height: &dyn Fn(i32, i32) -> Option<common::grid::Ground>,
) -> Vec<CoverInstance> {
    use qrz::Convert;
    let lattice = common_bevy::summary::summary_lattice(radius);
    let origin = region_key.origin();
    let mut surface = common_bevy::summary_mesh::LevelSurface::new(radius, origin, height);
    let mut out = Vec::new();
    for (&at, look) in dens {
        let Some(model) = common::den::MODELS.iter().position(|m| m.stem == look.archetype.den_model()) else { continue };
        let kind = Kind::Den(model as u8, look.cleared);
        let centre = map.convert(qrz::Qrz { z: 0, ..at } - origin).xz();
        for (piece, about, tile) in crate::systems::den::standing(at, *look, map) {
            if crate::systems::den::region_of(radius, tile) != region_key {
                continue;
            }
            let cell = lattice.cell_id(tile.0, tile.1);
            let stands = centre + about;
            let Some((y, normal)) = surface.at(stands).or_else(|| height(cell.0, cell.1).map(|z| (height_y(z.above(0)), Vec3::Y))) else { continue };
            out.push(CoverInstance {
                translation: Vec3::new(stands.x, y, stands.y),
                // The models' turn runs the other way about the vertical
                // from the GLB's.
                yaw: -(look.yaw + piece.yaw),
                tilt: if piece.lies { Quat::from_rotation_arc(Vec3::Y, normal) } else { Quat::IDENTITY },
                growth: 1.0,
                kind,
                variation: piece.mesh as u32,
                far: false,
            });
        }
    }
    out
}

/// A region's cover as models: one part per variation present, each the
/// variation's mesh and every instance drawn with it, in the band of the
/// level `band` counts from the tiles; and the furthest any stands up or
/// out from its foot.
fn model_parts<'a>(cover: impl Iterator<Item = &'a CoverInstance>, kit: &CoverKit, band: u32) -> (Vec<draw::CoverPart>, f32) {
    let mut parts: HashMap<(Kind, usize), Vec<draw::Instance>> = HashMap::new();
    let mut reach = 0.0f32;
    for t in cover {
        let all = kit.kit.of(t.kind);
        if all.is_empty() {
            continue;
        }
        let k = t.variation as usize % all.len();
        let v = &all[k];
        let scale = kit.kit.drawn_scale(t.kind, k, t.growth);
        reach = reach.max(v.height.max(v.width) * scale);
        parts.entry((t.kind, k)).or_default().push(draw::Instance::model(t.translation, t.yaw, t.tilt, scale, band));
    }
    let parts = parts
        .into_iter()
        .map(|((kind, k), instances)| draw::CoverPart {
            key: draw::StandKey::Model(kind, k),
            mesh: kit.kit.of(kind)[k].mesh.clone(),
            cards: None,
            instances,
        })
        .collect();
    (parts, reach)
}

/// A region's cover as cards: one part per model whose cards stand here,
/// each the shared quad and every instance drawn from that model's
/// pictures. A model's variations differ only by which layer of its
/// texture an instance names, so they go in together. The cards stand past
/// the ring, far enough that their overlaps do not show, so they keep the
/// quad's own depth.
fn card_parts(cover: &[CoverInstance], kit: &CoverKit) -> (Vec<draw::CoverPart>, f32) {
    let mut parts: HashMap<AssetId<Image>, (Arc<draw::Cards>, Vec<draw::Instance>)> = HashMap::new();
    let mut reach = 0.0f32;
    for t in cover {
        let all = kit.kit.of(t.kind);
        if all.is_empty() {
            continue;
        }
        let k = t.variation as usize % all.len();
        let v = &all[k];
        let Some(cards) = &v.cards else { continue };
        let scale = kit.kit.drawn_scale(t.kind, k, t.growth) * if t.far { FAR_BLOCK } else { 1.0 };
        reach = reach.max(cards.side.height.max(cards.side.width) * scale);
        parts
            .entry(cards.texture.id())
            .or_insert_with(|| (cards.clone(), Vec::new()))
            .1
            .push(draw::Instance::card(t.translation, t.yaw, scale, v.seed * draw::CARD_LAYERS, v.height * scale, t.far));
    }
    let parts = parts
        .into_iter()
        .map(|(texture, (cards, instances))| draw::CoverPart {
            key: draw::StandKey::Cards(texture),
            mesh: kit.kit.quad.clone(),
            cards: Some(cards),
            instances,
        })
        .collect();
    (parts, reach)
}

/// Stand `parts` on a region, in place of whatever it stood: a region
/// left standing nothing takes down what it stood.
fn stand(commands: &mut Commands, entity: Entity, parts: Vec<draw::CoverPart>, reach: f32) {
    if parts.is_empty() {
        commands.entity(entity).remove::<draw::RegionCover>();
    } else {
        commands.entity(entity).insert(draw::RegionCover::new(parts, reach));
    }
}

/// Stand a region of tiles' cover as models. None casts a shadow: the
/// cascades would draw every tree four times over for it.
pub fn spawn_models(commands: &mut Commands, entity: Entity, cover: &[CoverInstance], kit: &CoverKit) {
    let (parts, reach) = model_parts(cover.iter(), kit, 0);
    stand(commands, entity, parts, reach);
}

/// Stand a summary level's cover as cards, and the dens it stands as
/// models in the band of the `band`th level from the tiles, since a den
/// ships no cards and is a landmark seen whole.
pub fn spawn_cards(commands: &mut Commands, entity: Entity, cover: &[CoverInstance], kit: &CoverKit, band: u32) {
    let (mut parts, reach) = card_parts(cover, kit);
    let (dens, den_reach) = model_parts(cover.iter().filter(|t| matches!(t.kind, Kind::Den(..))), kit, band);
    parts.extend(dens);
    stand(commands, entity, parts, reach.max(den_reach));
}

/// Stand the cover of every region within reach of the camera as models
/// and those beyond the keep as cards, and take each down where the
/// other's ground begins: the region's origin is its measure, and a
/// region built before the kit loaded gets its cover here too.
#[allow(clippy::too_many_arguments)]
fn update_cover(
    mut commands: Commands,
    kit: Res<CoverKit>,
    mut summary_meshes: ResMut<crate::resources::SummaryMeshes>,
    origin: Res<crate::resources::RenderOrigin>,
    map: Res<common_bevy::resources::map::Map>,
    player_query: Query<&Transform, With<crate::components::Viewed>>,
    band: Res<crate::resources::CardBand>,
) {
    let Some(player) = player_query.single().ok().map(|t| t.translation) else { return };
    // The ring, or where it will be once the cuts are set.
    let ring = if band.inner > 0.0 { band.inner } else { common_bevy::summary::threshold_horiz(0) };

    for (key, state) in summary_meshes.states.iter_mut() {
        let Some(entity) = state.entity else { continue };
        // The tiles' cover is models and the summaries' is cards; the
        // ring between the two levels is where one leaves and the
        // other comes in, which is the shaders' to do. A region of tiles keeps
        // its models while it can reach the ring, and a summary's cards
        // stand from the moment its ground does.
        if key.r == 0 {
            let d = origin.render_tile(&map, key.origin()).xz().distance(player.xz());
            if !state.models_spawned && d <= ring + RING_MARGIN {
                spawn_models(&mut commands, entity, &state.cover, &kit);
                state.models_spawned = true;
            } else if state.models_spawned && d > ring + 2.0 * RING_MARGIN {
                commands.entity(entity).remove::<draw::RegionCover>();
                state.models_spawned = false;
            }
        } else if !state.cards_spawned {
            let band = crate::systems::den::DRAWN_AT.iter().position(|&r| r == key.r).unwrap_or(0) as u32;
            spawn_cards(&mut commands, entity, &state.cover, &kit, band);
            state.cards_spawned = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::{Cover, SITES};
    use common_bevy::components::entity_type::{decorator::Decorator, EntityType};
    use common_bevy::geometry::flat_top_tile_center;
    use common_bevy::resources::map::Map;
    use qrz::{Convert, Qrz};

    /// On flat wooded, rocky ground a region places one tree per filled
    /// site and one boulder per boulder slot, each standing on the surface
    /// within its own tile.
    /// Stakes drawn facing a way have their front, the GLB's -z, along
    /// that step over the grid: an instance's turn is a rotation about
    /// +y the other way.
    #[test]
    fn stakes_are_turned_to_face_their_way() {
        for (toward, &(q, r)) in common::cover::FACINGS.iter().enumerate() {
            let (x, z) = flat_top_tile_center(q, r, 1.0);
            let front = Quat::from_rotation_y(-facing_yaw(toward)) * Vec3::NEG_Z;
            // A model turned a sixth at a time lays each tile it was built on over the tile it is turned to
            if toward % 2 == 0 {
                let turn = (toward / 2) as u8;
                for fixture in common::building::Fixture::ALL {
                    for &tile in fixture.tiles() {
                        let centre = |(q, r): (i32, i32)| { let (x, z) = flat_top_tile_center(q, r, 1.0); Vec3::new(x, 0.0, z) };
                        let lain = Quat::from_rotation_y(-turn_yaw(turn)) * centre(tile);
                        assert!(lain.distance(centre(common::building::turned(tile, turn))) < 1e-4, "{fixture:?} turned {turn}: {tile:?}");
                    }
                }
            }
            assert!(front.abs_diff_eq(Vec3::new(x, 0.0, z).normalize(), 1e-4), "{toward}: {front:?}");
        }
    }

    #[test]
    fn a_region_places_one_instance_per_filled_slot() {
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        let region_lat = common_bevy::summary::mesh_region_lattice();
        let lattice = common_bevy::summary::summary_lattice(0);
        let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
        let mut expected = 0usize;
        for cell in region_lat.tiles_in_cell((0, 0)) {
            let (q, r) = lattice.cell_center(cell);
            let n = ((q - 3 * r).rem_euclid(8)) as usize;
            let mut cover = Cover::NONE;
            for k in 0..n.min(SITES.len()) {
                cover = cover.with(k, if k % 2 == 0 { Content::Pine } else { Content::Brush });
            }
            if n >= 4 {
                cover = cover.with_boulder(0).with_boulder(n - 2);
            }
            expected += cover.filled().count() + cover.boulders().count();
            map.insert(Qrz { q, r, z: 0 }, EntityType::Decorator(Decorator { cover, is_solid: true }));
        }
        let (oq, or) = lattice.cell_center(region_lat.cell_center((0, 0)));
        let (ox, oz) = flat_top_tile_center(oq, or, 1.0);
        let origin = Vec3::new(ox, 0.0, oz);
        let placed = place_cover(0, key, &map, &|q, r| map.ground_at(q, r));
        assert_eq!(placed.len(), expected);
        for t in &placed {
            assert!((t.translation.y - height_y(0.0)).abs() < 1e-4, "a tree off the ground at {:?}", t.translation);
            assert!((0.0..=1.0).contains(&t.growth));
            let world = t.translation + origin;
            let here: Qrz = map.convert(world);
            let (cx, cz) = flat_top_tile_center(here.q, here.r, 1.0);
            let own = (world.x - cx).hypot(world.z - cz);
            assert!(own < 0.87, "a tree {own} from its tile's centre, past the edge");
        }
    }

    /// A felled tree stands as its stump where it stood, turned as it was
    /// and as grown, and the tree beside it keeps its size.
    #[test]
    fn a_felled_tree_stands_as_its_stump() {
        let place = |cover: Cover| {
            let map = Map::new(qrz::Map::new(1.0, 0.8));
            map.insert(Qrz { q: 0, r: 0, z: 0 }, EntityType::Decorator(Decorator { cover, is_solid: true }));
            let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
            place_cover(0, key, &map, &|q, r| map.ground_at(q, r))
        };
        let wood = Cover::NONE.with(0, Content::Pine).with(1, Content::Deciduous);
        let felled = common::gathering::harvest(wood, common::SITE_SLOTS[0][0]).unwrap().cover;
        let (before, after) = (place(wood), place(felled));
        let find = |trees: &[CoverInstance], kind: Kind| *trees.iter().find(|t| t.kind == kind).unwrap();
        let (tree, stump) = (find(&before, Kind::Pine), find(&after, Kind::PineStump));
        assert_eq!((stump.translation, stump.yaw, stump.growth, stump.variation), (tree.translation, tree.yaw, tree.growth, tree.variation));
        let (standing, still) = (find(&before, Kind::Deciduous), find(&after, Kind::Deciduous));
        assert_eq!(standing.growth, still.growth);
        assert!(after.iter().all(|t| t.kind != Kind::Pine));
    }

    /// A pile lies where it was left, as its own material.
    #[test]
    fn a_pile_lies_as_its_kind() {
        let place = |cover: Cover| {
            let map = Map::new(qrz::Map::new(1.0, 0.8));
            map.insert(Qrz { q: 0, r: 0, z: 0 }, EntityType::Decorator(Decorator { cover, is_solid: true }));
            let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
            place_cover(0, key, &map, &|q, r| map.ground_at(q, r))
        };
        let crag = Cover::NONE.with_boulder(3).with_boulder(4).with_rock(common::Rock::Limestone);
        let mined = common::gathering::harvest(crag, 4).unwrap();
        let piled = common::gathering::left(mined.cover, mined.freed, mined.material);
        let placed = place(piled);
        assert_eq!(placed.iter().filter(|t| t.kind == Kind::Pile(common::Material::Limestone)).count(), 1);
        assert_eq!(placed.iter().filter(|t| t.kind == Kind::Boulder).count(), 1);
    }
}

/// A crag past the tiles stands boulders only in the summaries that read
/// rock, all in the far band, and more of them where more was read.
#[cfg(test)]
mod crag_tests {
    use super::*;
    use common::{Cover, Outcrop, Rock};

    fn crags(boulders: usize) -> Vec<CoverInstance> {
        let radius = common_bevy::summary::LOD_LEVELS[2];
        let region_lat = common_bevy::summary::mesh_region_lattice();
        let cells: Vec<(i32, i32)> = region_lat.tiles_in_cell((0, 0)).collect();
        let rocky = cells[cells.len() / 2];
        let face = (0..boulders).fold(Cover::NONE, |c, k| c.with_boulder(k)).with_rock(Rock::Basement);
        let outcrop = move |sq: i32, sr: i32| Some(if (sq, sr) == rocky { Outcrop::of(&[face; 7]) } else { Outcrop::NONE });
        let key = MeshRegionKey { r: radius, mn: 0, mm: 0 };
        place_crags(radius, key, &outcrop, &|_, _| Some(common::grid::Ground::level(0)))
    }

    #[test]
    fn a_crag_stands_where_its_summary_read_rock() {
        assert!(crags(0).is_empty());
        let (few, many) = (crags(1), crags(7));
        assert!(!few.is_empty() && many.len() >= few.len());
        assert_eq!(many.len(), TILE_SLOTS as usize, "a summary all rock stands every slot");
        assert!(many.iter().all(|t| t.far && t.kind == Kind::Boulder));
    }
}

#[cfg(test)]
mod scale_tests {
    use super::*;

    /// A tree's scale runs from a sapling's height to the grown height and
    /// never below the sapling; a bush from its small share to its model.
    #[test]
    fn growth_runs_from_a_sapling_to_grown() {
        let model = 5.0;
        assert!((Kit::scale(Kind::Pine, model, 0.0) * model - common::cover::SAPLING_HEIGHT).abs() < 1e-5);
        assert!((Kit::scale(Kind::Pine, model, 1.0) * model - model * common::cover::GROWN).abs() < 1e-5);
        let mut last = 0.0;
        for i in 0..=10 {
            let s = Kit::scale(Kind::Deciduous, 3.0, i as f32 / 10.0);
            assert!(s >= last);
            last = s;
        }
        assert!((Kit::scale(Kind::Brush, 1.0, 0.0) - BRUSH_SMALL).abs() < 1e-6);
        assert!((Kit::scale(Kind::Brush, 1.0, 1.0) - 1.0).abs() < 1e-6);
    }
}

/// The shared table of tree forms stays what the models are: a model rebuilt
/// taller or thicker fails here before collision and drawing part. A stump
/// is measured where it stands on the ground: under it, its trunk carries
/// on down its own taper, wider.
#[cfg(test)]
mod form_tests {
    /// Each mesh's primitives, each its vertices' positions.
    fn positions(model: &str) -> Vec<Vec<Vec<[f32; 3]>>> {
        let path = format!("{}/../../assets/models/{model}.glb", env!("CARGO_MANIFEST_DIR"));
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let json: serde_json::Value = serde_json::from_slice(&bytes[20..20 + len]).unwrap();
        // The binary chunk follows the JSON's: its length, type, then data
        let bin = &bytes[28 + len..];
        let index = |v: &serde_json::Value| v.as_u64().unwrap_or(0) as usize;
        let read = |accessor: usize| -> Vec<[f32; 3]> {
            let a = &json["accessors"][accessor];
            let view = &json["bufferViews"][index(&a["bufferView"])];
            let start = index(&view["byteOffset"]) + index(&a["byteOffset"]);
            let stride = view["byteStride"].as_u64().map_or(12, |s| s as usize);
            (0..index(&a["count"]))
                .map(|i| {
                    let at = |k: usize| f32::from_le_bytes(bin[start + i * stride + 4 * k..][..4].try_into().unwrap());
                    [at(0), at(1), at(2)]
                })
                .collect()
        };
        json["meshes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|mesh| mesh["primitives"].as_array().unwrap().iter().map(|p| read(index(&p["attributes"]["POSITION"]))).collect())
            .collect()
    }

    /// How far out along x or z a trunk stands where it meets the ground:
    /// along each of its sides, from a vertex of its lowest ring to the
    /// lowest vertex above the ground at the same bearing, where that side
    /// crosses the ground.
    fn at_ground(trunk: &[[f32; 3]]) -> f32 {
        let bearing = |v: &[f32; 3]| v[2].atan2(v[0]);
        let apart = |a: f32, b: f32| ((a - b + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI).abs();
        let lowest = trunk.iter().map(|v| v[1]).fold(f32::MAX, f32::min);
        trunk
            .iter()
            .filter(|v| v[1] - lowest < 1e-4)
            .filter_map(|low| {
                let high = trunk.iter().filter(|v| v[1] > 0.0 && apart(bearing(v), bearing(low)) < 1e-3).min_by(|a, b| a[1].total_cmp(&b[1]))?;
                let t = -low[1] / (high[1] - low[1]);
                let (x, z) = (low[0] + (high[0] - low[0]) * t, low[2] + (high[2] - low[2]) * t);
                Some(x.abs().max(z.abs()))
            })
            .fold(0.0, f32::max)
    }

    #[test]
    fn tree_forms_are_the_models() {
        let top = |prims: &Vec<Vec<[f32; 3]>>| prims.iter().flatten().map(|v| v[1]).fold(0.0, f32::max);
        for (tree, stump, forms) in [
            ("pine-tree", "pine-stump", common::cover::PINE_FORMS),
            ("deciduous-tree", "deciduous-stump", common::cover::DECIDUOUS_FORMS),
        ] {
            let trees = positions(tree);
            let stumps = positions(stump);
            assert_eq!(trees.len(), forms.len(), "{tree}'s variations");
            for (k, form) in forms.iter().enumerate() {
                let height = top(&trees[k]);
                let trunk = at_ground(&stumps[k][0]);
                let stump_height = top(&stumps[k]);
                assert!((height - form.height).abs() < 1e-3, "{tree} {k}: height {height} against {}", form.height);
                assert!((trunk - form.trunk).abs() < 1e-3, "{stump} {k}: trunk {trunk} against {}", form.trunk);
                assert!((stump_height - form.stump).abs() < 1e-3, "{stump} {k}: height {stump_height} against {}", form.stump);
            }
        }
    }
}
