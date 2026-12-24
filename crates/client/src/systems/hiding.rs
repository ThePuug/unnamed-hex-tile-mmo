//! The faces of the body under a worn piece are not drawn. A piece's node
//! extras list `covers`, the triangles its leather lies over of the mesh of
//! the body it is cut for, by the material they are of, and `kin`, the same
//! of each other body that wears that cut, by the body's name; they go while
//! it is worn. No piece hides any of another. The build drops the same faces
//! before it renders a proof sheet, so the sheet shows what the client draws.

use bevy::{
    gltf::{GltfExtras, GltfMaterialName},
    mesh::{morph::MorphAttributes, Indices},
    prelude::*,
};
use serde::Deserialize;
use std::collections::{BTreeSet, HashMap, HashSet};

use common_bevy::components::entity_type::EntityType;

use crate::systems::{
    actor::actor_name,
    equipment::{rig, SocketAnchor, Worn},
};

/// Triangles of a body's mesh, by the name of the material they are of: a
/// glTF mesh is a primitive to each of its materials, and a triangle's
/// number is its place in its own primitive.
type Triangles = HashMap<String, Vec<u32>>;

/// What a piece's node lies over: of the body it is cut for, and of each of
/// its `kin` by the body's name.
#[derive(Clone, Component, Debug, Deserialize, PartialEq)]
pub struct Covers {
    covers: Triangles,
    #[serde(default)]
    kin: HashMap<String, Triangles>,
}

impl Covers {
    /// The triangles covered of `body`'s primitive in `material`.
    fn of(&self, body: &str, material: &str) -> &[u32] {
        self.kin.get(body).unwrap_or(&self.covers).get(material).map_or(&[], Vec::as_slice)
    }
}

#[derive(Deserialize)]
struct Extras {
    #[serde(flatten)]
    covers: Option<Covers>,
    socket: Option<String>,
    /// A tether socket's loop round the body (`rope::Girth`)
    #[serde(rename = "loop")]
    girth: Option<[f32; 9]>,
}

fn triangles(mesh: &Mesh) -> Option<Vec<u32>> {
    Some(match mesh.indices() {
        Some(Indices::U32(v)) => v.clone(),
        Some(Indices::U16(v)) => v.iter().map(|&i| i as u32).collect(),
        None => (0..mesh.count_vertices() as u32).collect(),
    })
}

/// `mesh` drawing the triangles whose corners are `kept`, holding those
/// corners alone: a body's morph targets say something of every vertex,
/// many times over what the vertex is, and each copy has its own.
fn drawing(mesh: &Mesh, kept: Vec<u32>) -> Mesh {
    let mut place = HashMap::new();
    let mut used = Vec::new();
    let indices = kept
        .into_iter()
        .map(|vertex| {
            *place.entry(vertex).or_insert_with(|| {
                used.push(vertex);
                used.len() as u32 - 1
            })
        })
        .collect();
    let mut out = mesh.clone();
    // Every target says one thing of each vertex, a target after another
    let all = mesh.count_vertices().max(1);
    if let Some(targets) = mesh.get_morph_targets() {
        let kept: Vec<MorphAttributes> = targets.chunks(all).flat_map(|target| used.iter().map(|&vertex| target[vertex as usize])).collect();
        out.set_morph_targets(kept);
    }
    // One vertex to each index, in their order, is each attribute as used
    out.insert_indices(Indices::U32(used));
    out.duplicate_vertices();
    out.insert_indices(Indices::U32(indices));
    out
}

/// `mesh` with the triangles numbered in `faces` left out, or none where
/// that leaves nothing.
fn without_faces(mesh: &Mesh, faces: &BTreeSet<u32>) -> Option<Mesh> {
    let kept: Vec<u32> = triangles(mesh)?
        .chunks_exact(3)
        .enumerate()
        .filter(|(t, _)| !faces.contains(&(*t as u32)))
        .flat_map(|(_, tri)| tri.iter().copied())
        .collect();
    (!kept.is_empty()).then(|| drawing(mesh, kept))
}

/// The actor's worn set changed: hiding is recomputed once every piece is
/// bound.
#[derive(Component)]
pub struct Redress;

/// The mesh a primitive shipped with, kept while a copy with faces hidden
/// is drawn in its place.
#[derive(Component)]
pub struct Shipped(Handle<Mesh>);

/// Copies with faces hidden, by the shipped mesh and the faces hidden,
/// shared by every actor whose pieces cover those: few, whatever seeds and
/// maps are worn. None where every face is hidden.
#[derive(Default, Resource)]
pub struct HiddenMeshes(HashMap<(AssetId<Mesh>, BTreeSet<u32>), Option<Handle<Mesh>>>);

/// Reads what each newly spawned node declares: what of the body it
/// covers, the socket it hangs from, and the loop a pull closes round it.
pub fn parse_extras(
    mut commands: Commands,
    nodes: Query<(Entity, &GltfExtras), Added<GltfExtras>>,
) {
    for (node, extras) in &nodes {
        let Ok(parsed) = serde_json::from_str::<Extras>(&extras.value) else { continue };
        let mut node = commands.entity(node);
        if let Some(covers) = parsed.covers {
            node.insert(covers);
        }
        if let Some(socket) = parsed.socket {
            node.insert(SocketAnchor(socket));
        }
        if let Some(girth) = parsed.girth {
            node.insert(crate::systems::rope::Girth::from_extras(girth));
        }
    }
}

type Primitives<'w, 's> = Query<'w, 's, (&'static mut Mesh3d, &'static mut Visibility, Option<&'static Shipped>, Option<&'static GltfMaterialName>)>;

/// Draws `primitive` from its shipped mesh, or from the copy of it without
/// the `covered` faces. A primitive with nothing left to draw is hidden
/// outright rather than drawn from an empty index buffer.
fn redraw(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    cache: &mut HiddenMeshes,
    primitives: &mut Primitives,
    primitive: Entity,
    covered: &BTreeSet<u32>,
) {
    let Ok((mut mesh3d, mut visibility, shipped, _)) = primitives.get_mut(primitive) else { return };
    let shipped = match shipped {
        Some(s) => s.0.clone(),
        None => {
            commands.entity(primitive).insert(Shipped(mesh3d.0.clone()));
            mesh3d.0.clone()
        }
    };
    if covered.is_empty() {
        mesh3d.0 = shipped;
        *visibility = Visibility::Inherited;
        return;
    }
    let key = (shipped.id(), covered.clone());
    let handle = match cache.0.get(&key) {
        Some(handle) => handle.clone(),
        None => {
            let Some(copy) = meshes.get(&shipped).map(|mesh| without_faces(mesh, covered)) else { return };
            let handle = copy.map(|copy| meshes.add(copy));
            cache.0.insert(key, handle.clone());
            handle
        }
    };
    *visibility = if handle.is_some() { Visibility::Inherited } else { Visibility::Hidden };
    mesh3d.0 = handle.unwrap_or(shipped);
}

/// Redraws the actor's own mesh without the faces its pieces cover, once
/// all of them are bound.
pub fn hide_under(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut cache: ResMut<HiddenMeshes>,
    actors: Query<(Entity, &Children, &EntityType), With<Redress>>,
    worn: Query<&Worn>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
    covers: Query<&Covers>,
    mut primitives: Primitives,
) {
    for (actor, kids, typ) in &actors {
        let pieces: Vec<(Entity, &Worn)> = kids.iter().filter_map(|c| worn.get(c).ok().map(|w| (c, w))).collect();
        if pieces.iter().any(|(_, w)| !w.is_bound()) {
            continue;
        }
        commands.entity(actor).remove::<Redress>();

        // The actor's own mesh, under its rig, loses the faces its pieces cover.
        let body = actor_name(*typ);
        let all: HashSet<Entity> = pieces.iter().map(|(e, _)| *e).collect();
        let Some(rig) = rig(actor, body, &children, &parents, &names, &all) else { continue };
        let lying: Vec<&Covers> = pieces
            .iter()
            .flat_map(|&(piece, w)| w.nodes(piece, &children))
            .filter_map(|n| covers.get(n).ok())
            .collect();
        let body_mesh = format!("{body}-mesh");
        let body_nodes: Vec<Entity> = children
            .iter_descendants(rig)
            .filter(|&n| names.get(n).is_ok_and(|x| x.as_str() == body_mesh))
            .collect();
        for node in body_nodes {
            let drawn: Vec<Entity> = children.iter_descendants(node).filter(|&e| primitives.contains(e)).collect();
            for primitive in drawn {
                let covered: BTreeSet<u32> = {
                    let material = primitives.get(primitive).ok().and_then(|(.., name)| name).map_or("", |name| name.0.as_str());
                    lying.iter().flat_map(|covers| covers.of(body, material).iter().copied()).collect()
                };
                redraw(&mut commands, &mut meshes, &mut cache, &mut primitives, primitive, &covered);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology};

    #[test]
    fn covered_triangles_go_by_their_number() {
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0, 0.0, 0.0]; 4]);
        mesh.insert_indices(Indices::U16(vec![0, 1, 2, 1, 2, 3, 2, 3, 0]));
        let gone = BTreeSet::from([1]);
        let out = without_faces(&mesh, &gone).expect("indexed mesh");
        assert_eq!(out.indices(), Some(&Indices::U32(vec![0, 1, 2, 2, 3, 0])));
        assert!(without_faces(&mesh, &BTreeSet::from([0, 1, 2])).is_none(), "nothing left is nothing to draw");
    }

    /// A copy holds the vertices it draws and no other, and each keeps
    /// what every morph target says of it.
    #[test]
    fn a_copy_keeps_what_its_vertices_are() {
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        let at = |vertex: usize| [vertex as f32, 0.0, 0.0];
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, (0..6).map(at).collect::<Vec<_>>());
        mesh.insert_indices(Indices::U16(vec![0, 1, 2, 5, 4, 3]));
        let said = |target: usize, vertex: usize| MorphAttributes::new(Vec3::new(target as f32, vertex as f32, 0.0), Vec3::ZERO, Vec3::ZERO);
        mesh.set_morph_targets((0..2).flat_map(|target| (0..6).map(move |vertex| said(target, vertex))).collect());
        mesh.set_morph_target_names(vec!["a".into(), "b".into()]);
        let out = without_faces(&mesh, &BTreeSet::from([0])).expect("indexed mesh");
        assert_eq!(out.count_vertices(), 3);
        assert_eq!(out.morph_target_names(), mesh.morph_target_names());
        let positions = out.attribute(Mesh::ATTRIBUTE_POSITION).and_then(|v| v.as_float3()).unwrap().to_vec();
        let targets = out.get_morph_targets().unwrap();
        for (corner, &index) in triangles(&out).unwrap().iter().enumerate() {
            let vertex = [5, 4, 3][corner];
            assert_eq!(positions[index as usize], at(vertex));
            for target in 0..2 {
                assert_eq!(targets[target * 3 + index as usize], said(target, vertex));
            }
        }
    }

    /// A body of several materials loses of each what the piece says of
    /// that one.
    #[test]
    fn covers_are_of_the_material_they_name() {
        let parsed: Extras = serde_json::from_str(r#"{"covers":{"hide":[3,4],"belly":[0]},"socket":"waist","actor":"player"}"#).unwrap();
        let covers = parsed.covers.unwrap();
        assert_eq!((covers.of("player", "hide"), covers.of("player", "belly"), covers.of("player", "mouth")), (&[3, 4][..], &[0][..], &[][..]));
        assert_eq!(parsed.socket.as_deref(), Some("waist"));
        assert!(serde_json::from_str::<Extras>(r#"{"loop":[0,0,0,0,0,0,0,0,0]}"#).unwrap().covers.is_none());
    }

    /// A kin's mesh is its own, and its triangles are numbered apart: it
    /// loses what the piece says of it and nothing said of another.
    #[test]
    fn a_kin_loses_its_own_triangles() {
        let parsed: Extras = serde_json::from_str(r#"{"covers":{"hide":[3,4]},"kin":{"catkin":{"hide":[7]},"owlkin":{}}}"#).unwrap();
        let covers = parsed.covers.unwrap();
        assert_eq!((covers.of("player", "hide"), covers.of("catkin", "hide"), covers.of("owlkin", "hide")), (&[3, 4][..], &[7][..], &[][..]));
    }
}
