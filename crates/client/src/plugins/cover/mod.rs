//! The cover drawn: each tile's trees, bushes and stumps at its sites,
//! and its boulders and piles in its slots, as instances of a kind's
//! model. A mesh region says what it stands, as its [`draw::RegionCover`],
//! in its own frame; an island of the far ground says what stands on it
//! the same way ([`far_cover`]). Each stand — one entity of its own for
//! each model — gathers every region's instances into one instance buffer
//! (`draw`), so a region going or re-basing takes its instances with it
//! and the stand stays. A kind's GLB carries its variations as its
//! meshes; each is merged once into one mesh coloured by its materials.

pub mod cull;
pub mod draw;
pub mod fire;
pub mod outline;
pub mod shadow;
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
use common_bevy::systems::movement;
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
    /// What throws a player up a wall, whichever height it throws
    Bouncer,
    /// Stone built up off a cavern's floor
    Stalagmite,
    /// Stone hung from a cavern's roof: its model stands on its root and is
    /// drawn turned over
    Stalactite,
    /// The two grown into one, drawn from a cavern's floor to its roof
    Pillar,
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
    /// Whether which way it faces is seen: a den's or a hub's, and what a
    /// player builds. A card shows its front whoever looks and wherever
    /// from, so nothing of these is drawn as one.
    fn faces(self) -> bool {
        matches!(self, Kind::Den(..) | Kind::Hearth(_) | Kind::Raised(..) | Kind::Blockade)
    }

    /// Whether it stands small and by itself, and so is given up from afar
    /// once it is smaller than can be told. A tree is not: a wood is seen by
    /// all its trees together, and a den or a hub by all its pieces.
    fn scattered(self) -> bool {
        matches!(self, Kind::Brush | Kind::Reed | Kind::Boulder | Kind::PineStump | Kind::DeciduousStump | Kind::Bouncer | Kind::Stalagmite | Kind::Stalactite)
    }

    /// The pile `content` draws as.
    fn pile(content: Content) -> Option<Kind> {
        match content {
            Content::Pile(of) => Some(Kind::Pile(of)),
            Content::Bundle => Some(Kind::Bundle),
            _ => None,
        }
    }

    /// What water built that `content` draws as.
    fn drip(content: Content) -> Option<Kind> {
        match content {
            Content::Stalagmite => Some(Kind::Stalagmite),
            Content::Stalactite => Some(Kind::Stalactite),
            Content::Pillar => Some(Kind::Pillar),
            _ => None,
        }
    }

    fn is_pile(self) -> bool {
        matches!(self, Kind::Pile(_) | Kind::Bundle)
    }

    /// The number `shaders/biome.wesl` colours it by on an island of `biome`:
    /// nought for what was made by hand, which is the same anywhere. Past that a biome
    /// has four, by its place, for a pine, a broadleaf, a bush and stone.
    fn tint(self, biome: common::Biome) -> f32 {
        let of = match self {
            Kind::Pine => 0,
            Kind::Deciduous => 1,
            Kind::Brush | Kind::Reed => 2,
            Kind::Boulder | Kind::Stalagmite | Kind::Stalactite | Kind::Pillar => 3,
            _ => return 0.0,
        };
        (1 + 4 * biome as usize + of) as f32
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
    (Kind::Pile(common::Material::Metal), "models/metal-pile.glb"),
    (Kind::Pile(common::Material::Component), "models/component-pile.glb"),
    (Kind::Bundle, "models/bundle.glb"),
    (Kind::Blockade, "models/blockade.glb"),
    (Kind::Bouncer, "models/bouncer.glb"),
    (Kind::Stalagmite, "models/stalagmite.glb"),
    (Kind::Stalactite, "models/stalactite.glb"),
    (Kind::Pillar, "models/pillar.glb"),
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
pub fn turn_yaw(turn: u8) -> f32 {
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

/// One variation of a kind: its mesh in the tree's own frame, foot at the
/// origin, up +y, the GLB's units the world's, and its height there; and
/// its model's cards, where the model shipped them, with which seed of
/// the model it is, the layer its pictures start at.
pub struct Variation {
    pub mesh: Handle<Mesh>,
    pub height: f32,
    /// Its footprint across.
    pub width: f32,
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

    /// The mesh `kind` stands as by `variation`, whichever number that is, and
    /// the scale it is drawn at grown: what draws one by itself.
    pub fn model(&self, kind: Kind, variation: u32) -> Option<(Handle<Mesh>, f32)> {
        let all = self.of(kind);
        let k = (variation as usize).checked_rem(all.len())?;
        Some((all[k].mesh.clone(), self.drawn_scale(kind, k, 1.0)))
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
            Kind::Den(..) | Kind::Hearth(..) | Kind::Raised(..) | Kind::Bouncer => 1.0,
            _ if kind.is_pile() => 1.0,
            Kind::Brush | Kind::Reed => BRUSH_SMALL + (1.0 - BRUSH_SMALL) * growth,
            Kind::Boulder => common::cover::boulder_scale(growth),
            Kind::Stalagmite => common::cover::drip_scale(common::cover::STALAGMITE_SCALE, growth),
            Kind::Stalactite => common::cover::drip_scale(common::cover::STALACTITE_SCALE, growth),
            Kind::Pillar => common::cover::drip_scale(PILLAR_SCALE, growth),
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
    /// How far the rock over it shuts out the sky, none to whole, as the
    /// ground it is on is told it.
    pub shut: f32,
    /// The biome of the island it stands on, by which it is coloured: a meadow's
    /// until whoever stands it there says another.
    pub biome: common::Biome,
}

pub struct CoverPlugin;

impl Plugin for CoverPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((draw::CoverDrawPlugin, cull::CullPlugin, shadow::CoverShadowPlugin, outline::OutlinePlugin));
        app.add_systems(Startup, begin_loading);
        app.add_systems(Update, draw::update_stands);
        app.add_systems(Update, (fire::kindle.run_if(resource_exists::<CoverKit>), fire::flicker).chain());
        app.add_systems(Startup, sparkle::setup);
        app.add_systems(Update, (sparkle::scatter.run_if(resource_exists::<CoverKit>), sparkle::twinkle).chain());
        app.add_systems(Update, load_kit.run_if(resource_exists::<Loading>));
        app.add_systems(
            Update,
            update_cover
                .run_if(resource_exists::<CoverKit>)
                .after(crate::systems::world::poll_summary_meshes),
        );
    }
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
        // them stands as itself on the far ground.
        let cards = gltf
            .nodes
            .first()
            .filter(|_| !kind.faces())
            .and_then(|n| gltf_nodes.get(n))
            .and_then(|n| n.extras.as_ref())
            .and_then(|e| CardDecl::parse(&e.value))
            .and_then(|d| d.cards(&asset_server))
            .map(Arc::new);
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
            let glow = glowing(&merged);
            let variation = Variation { mesh: meshes.add(merged), height, width, cards: cards.clone(), seed: seed as u32, glow };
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

impl Stood {
    /// It standing upright with its foot at height `y`.
    pub fn upright(self, y: f32) -> CoverInstance {
        CoverInstance { translation: Vec3::new(self.at.x, y, self.at.y), yaw: self.yaw, tilt: Quat::IDENTITY, growth: self.growth, kind: self.kind, variation: self.variation, shut: 0.0, biome: common::Biome::Meadow }
    }

    /// It under rock that shuts out the sky by `shut`, on a floor at height
    /// `y` with the roof at `roof`: hung from that, grown from the one to the
    /// other, or standing.
    pub fn under_rock(self, y: f32, roof: f32, shut: f32) -> CoverInstance {
        let stands = match self.kind {
            Kind::Stalactite => self.hung(roof, roof - y),
            Kind::Pillar => self.spanning(y, roof - y),
            _ => self.upright(y),
        };
        CoverInstance { shut, ..stands }
    }

    /// It standing from a floor at height `y` up through the `air` to the roof.
    fn spanning(self, y: f32, air: f32) -> CoverInstance {
        CoverInstance { growth: air / common::cover::PILLAR_HEIGHT / PILLAR_SCALE[1], ..self.upright(y) }
    }

    /// It hung from a roof at height `y`, its root a little in the rock, no
    /// longer than leaves [`HEADWAY`] of the `air` under it.
    fn hung(self, y: f32, air: f32) -> CoverInstance {
        let [small, large] = common::cover::STALACTITE_SCALE;
        let most = ((air - HEADWAY) / common::cover::STALACTITE_LENGTH - small) / (large - small);
        CoverInstance { tilt: Quat::from_rotation_x(std::f32::consts::PI), growth: self.growth.min(most.max(0.0)), ..self.upright(y + 0.05) }
    }
}

/// The scales a pillar is drawn at, from no air between its floor and its roof
/// to more than one stands in: its growth is how far up it stands of that.
const PILLAR_SCALE: [f32; 2] = [0.0, 8.0];

/// How much air is left under what hangs from a roof, in world units: a
/// player's height and a jump.
const HEADWAY: f32 = 3.4;

/// Everything the tile `(q, r)` with `cover` stands, each handed to
/// `stand` with its place measured from the centre of tile `from`: what
/// grows at each site and each stump, each pile and boulder in its slot,
/// and the bouncer, construct or fixture on its centre. The one rule for what a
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
    // What water built stands in its slot as a boulder does, or hangs over it
    for k in 0..TILE_SLOTS as usize {
        let Some(kind) = Kind::drip(cover.content(k)) else { continue };
        let sway = common::boulder_sway(q, r, k);
        stand(Stood { at: boulder_center(dq, dr, k, &sway).into(), yaw: sway.yaw as f32, growth: common::cover::drip_growth(q, r, k), kind, variation: sway.variation });
    }
    let centre = Vec2::from(flat_top_tile_center(dq, dr, 1.0));
    // A bouncer stands on its tile's centre, where the physics has it
    if cover.bouncer().is_some() {
        let sway = common::boulder_sway(q, r, 0);
        stand(Stood { at: centre, yaw: sway.yaw as f32, growth: 1.0, kind: Kind::Bouncer, variation: sway.variation });
    }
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

/// What is built on a tile with `cover` as it is drawn there, about the tile's
/// centre: a construct, or what a hub raised or is raising.
pub fn built_on(cover: common::Cover, tile: (i32, i32)) -> Option<Stood> {
    let mut found = None;
    standing_on(cover, tile, tile, |stood| {
        if stood.kind.faces() {
            found = Some(stood);
        }
    });
    found
}

/// The cover of a mesh region, from the map's covers: one instance per
/// filled site, stump, pile and boulder slot of every tile of the region,
/// standing on the drawn surface at its slot, from the region's origin
/// tile; and what lies on a tile under the ground, on that tile's own
/// floor, or hung from the rock over it. Reads the map's covers and the
/// ground's heights and nothing else, so it runs where the ground is built;
/// a tile not yet streamed in stands nothing, and a tree at the rim, where a
/// tile beside its own is not there yet, stands at its tile's own height.
pub fn place_cover(
    region_key: MeshRegionKey,
    map: &common_bevy::resources::map::Map,
    height: &dyn Fn(i32, i32) -> Option<common::grid::Ground>,
) -> Vec<CoverInstance> {
    let origin = region_key.origin();
    let bends = |q: i32, r: i32| map.bends_at(q, r);
    let mut surface = common_bevy::summary_mesh::LevelSurface::new(0, origin, height, &bends);
    let mut out = Vec::new();
    for (q, r) in common_bevy::summary::mesh_region_lattice().tiles_in_cell((region_key.mn, region_key.mm)) {
        let Some(ground) = height(q, r) else { continue };
        let cover = map.cover_at(q, r);
        if !cover.is_empty() {
            standing_on(cover, (q, r), (origin.q, origin.r), |stood| {
                let y = surface.on((q, r), stood.at).map_or(height_y(ground.above(0)), |(y, _)| y);
                out.push(stood.upright(y));
            });
        }
        // What lies under rock or on a bridge stands on its own floor, or hangs from the
        // rock over that, each as it is drawn: the surface here is the open
        // ground's.
        let from = qrz::Qrz { z: 0, ..origin };
        for floor in map.column(q, r).into_iter().filter(|floor| !map.open(*floor)) {
            standing_on(map.cover_on(floor), (q, r), (origin.q, origin.r), |stood| {
                let y = movement::surface_y_from(from, stood.at, floor, map);
                let roof = movement::roof_y_under(from, stood.at, floor, map).unwrap_or(y);
                out.push(stood.under_rock(y, roof, movement::shut_under(from, stood.at, floor, map)));
            });
        }
    }
    out
}

/// Each piece of the den on `at` as drawn, its place measured from the
/// centre of tile `from`, with the tile it stands in: on the surface that
/// `surface` gives, its height and slope, for that tile and place, turned
/// with its den; a lying piece tipped onto the slope, a standing one
/// upright. A piece it gives none for stands nowhere.
pub fn den_pieces(
    at: qrz::Qrz,
    look: common_bevy::den::DenLook,
    from: qrz::Qrz,
    map: &common_bevy::resources::map::Map,
    mut surface: impl FnMut((i32, i32), Vec2) -> Option<(f32, Vec3)>,
) -> Vec<((i32, i32), CoverInstance)> {
    use qrz::Convert;
    let Some(model) = common::den::MODELS.iter().position(|m| m.stem == look.archetype.den_model()) else { return Vec::new() };
    let centre = map.convert(qrz::Qrz { z: 0, ..at } - qrz::Qrz { z: 0, ..from }).xz();
    crate::systems::places::standing(at, look, map)
        .filter_map(|(piece, about, tile)| {
            let stands = centre + about;
            let (y, normal) = surface(tile, stands)?;
            Some((tile, CoverInstance {
                translation: Vec3::new(stands.x, y, stands.y),
                // The models' turn runs the other way about the vertical
                // from the GLB's.
                yaw: -(look.yaw + piece.yaw),
                tilt: if piece.lies { Quat::from_rotation_arc(Vec3::Y, normal) } else { Quat::IDENTITY },
                growth: 1.0,
                kind: Kind::Den(model as u8, look.cleared),
                variation: piece.mesh as u32,
                shut: 0.0,
                biome: common::Biome::Meadow,
            }))
        })
        .collect()
}

/// The dens a mesh region stands: each piece whose origin lies in a tile of
/// the region, on the drawn surface at its origin, from the region's origin
/// tile. A piece whose ground is not there yet stands nowhere.
pub fn place_dens(
    region_key: MeshRegionKey,
    places: &crate::systems::places::Places,
    map: &common_bevy::resources::map::Map,
    height: &dyn Fn(i32, i32) -> Option<common::grid::Ground>,
) -> Vec<CoverInstance> {
    let origin = region_key.origin();
    let bends = |q: i32, r: i32| map.bends_at(q, r);
    let mut surface = common_bevy::summary_mesh::LevelSurface::new(0, origin, height, &bends);
    let mut on = |tile: (i32, i32), stands: Vec2| {
        let here = crate::systems::places::region_of(tile) == region_key;
        here.then(|| surface.at(stands).or_else(|| height(tile.0, tile.1).map(|z| (height_y(z.above(0)), Vec3::Y)))).flatten()
    };
    places.dens().flat_map(|(at, look)| den_pieces(at, look, origin, map, &mut on)).map(|(_, piece)| piece).collect()
}

/// A region's cover as models: one part per variation present, each the
/// variation's mesh and every instance drawn with it, one patch of them,
/// since a region of tiles is no wider than a patch.
fn model_parts(cover: &[CoverInstance], kit: &CoverKit) -> Vec<draw::CoverPart> {
    let mut parts: HashMap<(Kind, usize), Vec<draw::Placed>> = HashMap::new();
    for t in cover {
        let all = kit.kit.of(t.kind);
        if all.is_empty() {
            continue;
        }
        let k = t.variation as usize % all.len();
        let v = &all[k];
        let scale = kit.kit.drawn_scale(t.kind, k, t.growth);
        parts.entry((t.kind, k)).or_default().push(draw::Placed {
            instance: draw::Instance::model(t.translation, t.yaw, t.tilt, scale).under_rock(t.shut).tinted(t.kind.tint(t.biome)),
            reach: v.height.max(v.width) * scale, hangs: t.kind == Kind::Stalactite,
            patch: (0, 0),
        });
    }
    parts.into_iter().map(|((kind, k), placed)| draw::CoverPart::new(draw::StandKey::Model(kind, k), kit.kit.of(kind)[k].mesh.clone(), None, placed)).collect()
}

/// How far a patch of cards reaches from its middle, in tiles: some 67
/// world units across, twice a region of tiles. Each patch is told in or out
/// of sight every frame, and a card is two triangles: patches half as wide
/// cost the CPU more than the cards they keep out cost the GPU.
const PATCH_RADIUS: u32 = 19;

/// What a far island stands, each with the tile it stands on, patch by
/// patch ([`PATCH_RADIUS`]) and past the ring alone. What has cards stands
/// as them: one part per model, the shared quad and every instance drawn
/// from that model's pictures, whose variations differ only by which layer
/// of its texture an instance names and so go in together. What has none,
/// a den's pieces and what is built ([`Kind::faces`]), stands as its
/// model: there are few of them to an island. What is scattered
/// ([`Kind::scattered`]) is left out where it is smaller than the
/// `tolerance` at its place. The cards are far enough that their overlaps do
/// not show, so they keep the quad's own depth. None where nothing stands.
pub fn far_cover(cover: impl Iterator<Item = ((i32, i32), CoverInstance)>, kit: &Kit, island: world::CellId, tolerance: impl Fn(Vec2) -> f32) -> Option<draw::RegionCover> {
    let mut parts: HashMap<AssetId<Image>, (Arc<draw::Cards>, Vec<draw::Placed>)> = HashMap::new();
    let mut models: HashMap<(Kind, usize), Vec<draw::Placed>> = HashMap::new();
    let patches = common::HexLattice::new(PATCH_RADIUS);
    for ((q, r), t) in cover {
        let all = kit.of(t.kind);
        if all.is_empty() {
            continue;
        }
        let k = t.variation as usize % all.len();
        let v = &all[k];
        let scale = kit.drawn_scale(t.kind, k, t.growth);
        if t.kind.scattered() && v.height.max(v.width) * scale < tolerance(t.translation.xz()) {
            continue;
        }
        // A card stands upright on its foot, so what hangs is its model.
        let Some(cards) = v.cards.as_ref().filter(|_| t.kind != Kind::Stalactite) else {
            models.entry((t.kind, k)).or_default().push(draw::Placed {
                instance: draw::Instance::model(t.translation, t.yaw, t.tilt, scale).far().under_rock(t.shut).tinted(t.kind.tint(t.biome)),
                reach: v.height.max(v.width) * scale, hangs: t.kind == Kind::Stalactite,
                patch: patches.cell_id(q, r),
            });
            continue;
        };
        parts.entry(cards.texture.id()).or_insert_with(|| (cards.clone(), Vec::new())).1.push(draw::Placed {
            instance: draw::Instance::card(t.translation, t.yaw, scale, v.seed * draw::CARD_LAYERS, v.height * scale).under_rock(t.shut).tinted(t.kind.tint(t.biome)),
            reach: cards.side.height.max(cards.side.width) * scale, hangs: false,
            patch: patches.cell_id(q, r),
        });
    }
    let cards = parts.into_iter().map(|(texture, (cards, placed))| draw::CoverPart::new(draw::StandKey::Cards(texture, island), kit.quad.clone(), Some(cards), placed));
    let models = models.into_iter().map(|((kind, k), placed)| draw::CoverPart::new(draw::StandKey::Model(kind, k), kit.of(kind)[k].mesh.clone(), None, placed));
    let parts: Vec<draw::CoverPart> = cards.chain(models).collect();
    (!parts.is_empty()).then(|| draw::RegionCover::new(parts))
}

/// Stand a region of tiles' cover as models, in place of whatever it stood:
/// one left standing nothing takes down what it stood.
pub fn spawn_models(commands: &mut Commands, entity: Entity, cover: &[CoverInstance], kit: &CoverKit) {
    let parts = model_parts(cover, kit);
    if parts.is_empty() {
        commands.entity(entity).remove::<draw::RegionCover>();
    } else {
        commands.entity(entity).insert(draw::RegionCover::new(parts));
    }
}

/// Stand the cover of every region of tiles while it can reach the ring,
/// past which the far ground stands the trees as cards, and take it down
/// beyond: the region's origin is its measure, and a region built before
/// the kit loaded gets its cover here too.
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
        let d = origin.render_tile(&map, key.origin()).xz().distance(player.xz());
        if !state.models_spawned && d <= ring + RING_MARGIN {
            spawn_models(&mut commands, entity, &state.cover, &kit);
            state.models_spawned = true;
        } else if state.models_spawned && d > ring + 2.0 * RING_MARGIN {
            commands.entity(entity).remove::<draw::RegionCover>();
            state.models_spawned = false;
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

    /// On a floor under rock a stalagmite stands on the floor and a stalactite
    /// hangs from the roof, point down and clear of who walks under it, and a
    /// pillar reaches from the one to the other.
    #[test]
    fn what_water_built_stands_and_hangs_in_a_cavern() {
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
        let mut hung = 0;
        for (q, r) in common_bevy::summary::mesh_region_lattice().tiles_in_cell((0, 0)) {
            map.insert(Qrz { q, r, z: 30 }, EntityType::Decorator(Decorator { cover: Cover::NONE, is_solid: true }));
            let cover = Cover::NONE.with_drip(1, false).with_drip(4, true).with_pillar(2);
            let floor = common::grid::Floor { ground: 2.into(), roof: 12.into(), water: None };
            map.insert_under(q, r, floor, EntityType::Decorator(Decorator { cover, is_solid: true }));
        }
        for t in place_cover(key, &map, &|q, r| map.ground_at(q, r)) {
            assert!((t.shut - 1.0).abs() < 1e-5, "the sun lights a {:?} under rock: {}", t.kind, t.shut);
            let tip = t.translation + t.tilt * Vec3::Y * common::cover::STALACTITE_LENGTH * Kit::scale(t.kind, 1.0, t.growth);
            if t.kind == Kind::Stalactite {
                hung += 1;
                assert!((t.translation.y - height_y(12.0)).abs() < 0.2, "its root is off the roof: {:?}", t.translation);
                assert!(tip.y < t.translation.y && tip.y >= height_y(2.0) + HEADWAY - 1e-3 || t.growth == 0.0, "it hangs to {} over a floor at {}", tip.y, height_y(2.0));
            } else {
                if t.kind == Kind::Pillar {
                    let top = t.translation.y + common::cover::PILLAR_HEIGHT * Kit::scale(t.kind, 1.0, t.growth);
                    assert!((top - height_y(12.0)).abs() < 1e-3, "a pillar up to {top} under a roof at {}", height_y(12.0));
                }
                assert!(matches!(t.kind, Kind::Stalagmite | Kind::Pillar) && t.tilt == Quat::IDENTITY);
                assert!((t.translation.y - height_y(2.0)).abs() < 1e-4);
            }
        }
        assert!(hung > 0);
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
        let placed = place_cover(key, &map, &|q, r| map.ground_at(q, r));
        assert_eq!(placed.len(), expected);
        for t in &placed {
            assert!((t.translation.y - height_y(0.0)).abs() < 1e-4, "a tree off the ground at {:?}", t.translation);
            assert_eq!(t.shut, 0.0, "the sky is shut out over open ground");
            assert!((0.0..=1.0).contains(&t.growth));
            let world = t.translation + origin;
            let here: Qrz = map.convert(world);
            let (cx, cz) = flat_top_tile_center(here.q, here.r, 1.0);
            let own = (world.x - cx).hypot(world.z - cz);
            assert!(own < 0.87, "a tree {own} from its tile's centre, past the edge");
        }
    }

    /// From afar a bush is given up once it is smaller than can be told, and
    /// a tree no larger never is.
    #[test]
    fn what_is_scattered_is_given_up_from_afar_and_a_tree_is_not() {
        let variation = || vec![Variation { mesh: Handle::default(), height: 1.0, width: 1.0, cards: None, seed: 0, glow: None }];
        let kit = Kit { kinds: [(Kind::Brush, variation()), (Kind::Pine, variation())].into(), quad: Handle::default() };
        let stood = |kind, x| Stood { at: Vec2::new(x, 0.0), yaw: 0.0, growth: 1.0, kind, variation: 0 }.upright(0.0);
        let cover = || [Kind::Brush, Kind::Pine].into_iter().flat_map(|kind| [1.0, 100.0].map(|x| ((x as i32, 0), stood(kind, x))));
        let stands = |tolerance: f32| {
            let parts = far_cover(cover(), &kit, (0, 0), |at| at.x * tolerance).expect("something stands").parts;
            let of = |kind| parts.iter().filter(|part| part.key == draw::StandKey::Model(kind, 0)).map(|part| part.instances.len()).sum::<usize>();
            (of(Kind::Brush), of(Kind::Pine))
        };
        assert_eq!(stands(0.0), (2, 2));
        assert_eq!(stands(0.1), (1, 2));
    }

    /// A felled tree stands as its stump where it stood, turned as it was
    /// and as grown, and the tree beside it keeps its size.
    #[test]
    fn a_felled_tree_stands_as_its_stump() {
        let place = |cover: Cover| {
            let map = Map::new(qrz::Map::new(1.0, 0.8));
            map.insert(Qrz { q: 0, r: 0, z: 0 }, EntityType::Decorator(Decorator { cover, is_solid: true }));
            let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
            place_cover(key, &map, &|q, r| map.ground_at(q, r))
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
            place_cover(key, &map, &|q, r| map.ground_at(q, r))
        };
        let crag = Cover::NONE.with_boulder(3).with_boulder(4).with_rock(common::Rock::Limestone);
        let mined = common::gathering::harvest(crag, 4).unwrap();
        let piled = common::gathering::left(mined.cover, mined.freed, mined.material);
        let placed = place(piled);
        assert_eq!(placed.iter().filter(|t| t.kind == Kind::Pile(common::Material::Limestone)).count(), 1);
        assert_eq!(placed.iter().filter(|t| t.kind == Kind::Boulder).count(), 1);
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

    /// A bouncer is drawn as wide as the physics has it, and low enough to
    /// be come onto.
    #[test]
    fn a_bouncer_is_as_wide_as_it_throws() {
        use common_bevy::systems::movement::{BOUNCER_RADIUS, WAIST};
        for (k, prims) in positions("bouncer").iter().enumerate() {
            let points = || prims.iter().flatten();
            let wide = points().map(|v| v[0].hypot(v[2])).fold(0.0, f32::max);
            let high = points().map(|v| v[1]).fold(0.0, f32::max);
            assert!((wide - BOUNCER_RADIUS).abs() < 0.05 && high < WAIST, "bouncer {k} is {wide} wide and {high} high");
        }
    }

    #[test]
    fn what_water_built_is_as_large_as_its_models() {
        let most = |model: &str, of: fn(&[f32; 3]) -> f32| positions(model).iter().flatten().flatten().map(of).fold(0.0, f32::max);
        let near = |said: f32, is: f32| (said / is - 1.0).abs() < 0.25;
        assert!(near(common::cover::STALAGMITE_HEIGHT, most("stalagmite", |p| p[1])));
        assert!(near(common::cover::STALACTITE_LENGTH, most("stalactite", |p| p[1])));
        assert!(common::cover::STALAGMITE_RADIUS < most("stalagmite", |p| p[0].hypot(p[2])));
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
