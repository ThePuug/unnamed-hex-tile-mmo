//! Mesh region assembly on the terrain surface — one builder for every LoD
//! level.

//! A region is a radius-9 hex ball of lattice cells (271) at the level's
//! scale, one mesh each. At r = 0 the lattice is the tile grid and a region
//! is a chunk: every tile is a fan from its centre to six corners shared
//! with its neighbours (`crate::surface`), with a wall where the corner
//! rule leaves one. Above the tiles the cells are summaries and a level is
//! a plain surface through their centres: one vertex to a cell, a triangle
//! between each three that meet, no corner and no face, so a cliff there
//! is a slope. Every centre of a level is a centre of the level below it,
//! so a coarser level's vertices are all the finer's own. Adjacent regions
//! place the vertices they share from the same heights and meet without
//! seams. The only other geometry is a curtain under each edge on a
//! region's rim: it closes the horizon and unbuilt ground, and once the
//! neighbour exists it hangs under a closed surface where nothing can see
//! it.

//! Every vertex also carries the coarser level's surface at its position —
//! height and normal, as that level draws them — so the renderer can morph
//! the finer surface onto the coarser one across the transition strip and
//! the two meet without a step at the cut.

use std::collections::{HashMap, HashSet};

use bevy::math::{Vec2, Vec3, Vec3Swizzles};
use common::cover::{Canopy, Content};
use common::summary::{SummaryCell, PARTS};

use common::grid::Ground;
use crate::{
    chunk::{self, ChunkId},
    geometry::{flat_top_tile_center, hex_ball_tiles},
    summary::{
        Band, SummaryLattice, canonical_vertex_id, coarser_level, level_depth_bias,
        mesh_region_lattice, summary_lattice,
    },
    surface::{
        CORNER_NEIGHBOURS, centre_normal, corner_normal, corner_offsets, fan_weights, own_corner_z,
        height_y,
    },
};

/// Key identifying a mesh region within a specific distance band.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct MeshRegionKey {
    /// Summary radius for this band.
    pub r: u32,
    /// Mesh region lattice coordinates (in summary-lattice space).
    pub mn: i32,
    pub mm: i32,
}

impl MeshRegionKey {
    /// The tile the region is built and placed about: its centre cell's
    /// centre, at `z = 0`.
    pub fn origin(&self) -> qrz::Qrz {
        let (q, r) = summary_lattice(self.r).cell_center(mesh_region_lattice().cell_center((self.mn, self.mm)));
        qrz::Qrz { q, r, z: 0 }
    }
}

/// Result of building a mesh region.
pub struct SummaryMeshResult {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Per vertex, the coarser level's surface at it, in this mesh's frame:
    /// normal xyz, height w. The vertex's own normal and height at the
    /// coarsest level, which has nothing to morph onto.
    pub coarse: Vec<[f32; 4]>,
    /// Per vertex, the canopy over its cell as [`canopy_vertex`] states it;
    /// empty when the level was built without one.
    pub canopy: Vec<[f32; 4]>,
    /// Per vertex of a level built with its water, how far under that
    /// water the ground stands there, in world units, then nothing: over
    /// nought at a summary holding water, and at one beside it as far
    /// under nought as it stands over that water. Between them the ground
    /// crosses nought along the water's own level, which is where its
    /// painted water ends. Empty for the tiles and for a level built
    /// without.
    pub under: Vec<[f32; 2]>,
    /// Per vertex of a water mesh, where it stands by a fall: how far down
    /// the fall's face, none at its lip to whole at its foot, then how far
    /// the water falls there, in world units. On a surface the first is
    /// none and the second how much of a fall reaches that vertex: the
    /// whole of it where it lands, and less out to [`FOAM_REACH`] of it
    /// away. Empty for ground.
    pub falls: Vec<[f32; 2]>,
    /// Per vertex of a water mesh, the way the water runs there, a unit
    /// vector on the ground, or nothing where it stands still: a cell's
    /// own at its middle, and at a corner the way the cells sharing it
    /// run between them. Empty for ground.
    pub courses: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// The triangles of a water mesh that are its falls' faces, apart from
    /// `indices`, over the same vertices: a fall is drawn whole, where the
    /// water lying level is seen through. Empty for ground.
    pub fall_indices: Vec<u32>,
    pub tri_count: u32,
}

/// A summary's canopy as a vertex carries it: over its nine parts, the
/// mean density, then the density's pine, deciduous and brush parts,
/// which sum to it. Parts interpolate across a fan the way a premultiplied
/// colour does — a wood's edge against bare ground thins without shifting
/// hue — where shares would fade twice and counts would not blend at all.
pub fn canopy_vertex(parts: &[Canopy; PARTS]) -> [f32; 4] {
    let whole = common::cover::CANOPY_WHOLE as f32 * PARTS as f32;
    let share = |kind: Content| parts.iter().map(|p| p.share(kind) as f32).sum::<f32>() / whole;
    let density = parts.iter().map(|p| p.filled().min(common::cover::CANOPY_WHOLE) as f32).sum::<f32>() / whole;
    [density, share(Content::Pine), share(Content::Deciduous), share(Content::Brush)]
}

/// The density from which a canopy reads closed: its colour lies over the
/// ground in full. The terrain shaders read it from the level's material.
pub const CANOPY_FULL: f32 = 0.33;

/// Cells in a mesh region: the hex ball of `MESH_REGION_RADIUS`.
pub const MESH_REGION_CELLS: u32 = hex_ball_tiles(crate::summary::MESH_REGION_RADIUS);

/// How far under its painted water a summary standing under it lies, in
/// world units: its height is a step under the surface, and the surface
/// is drawn half a step under its level, as a tile's water is.
pub const PAINTED_DEPTH: f32 = 0.5 * common::grid::RISE;

/// How a summary stands to the water painted on a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Painted {
    /// Its height is a step under its water (`common::summary::UNDER`):
    /// it tells where the water's level lies.
    Under,
    /// Water crosses some part of it and it stands on its own ground: a
    /// bank, or a stream narrower than it.
    Crossed,
    /// No water in it.
    Dry,
}

/// Downward curtain depth (WU) under edges facing unbuilt cells. Deep enough
/// to cover the relief between a built region and the ground beside it.
pub const CURTAIN_DEPTH_WU: f32 = 24.0;

/// A tile's fan as it is drawn: the centre in XZ from the centre of the
/// frame's tile, centre and corner heights in world Y before the level's
/// depth bias, and the vertex normals. Corners are the cell's own by
/// [`own_corner_z`].
pub struct Fan {
    pub centre: Vec2,
    pub centre_y: f32,
    pub corner_y: [f32; 6],
    pub centre_n: Vec3,
    pub corner_n: [Vec3; 6],
}

/// The fan of `cell` on `lattice` from a height lookup over it, in the
/// frame of tile `frame`: every centre is taken as a tile difference from
/// it before it becomes a vector, so the fan is exact however far out it
/// is. None while the cell or one of its six neighbours is absent: a
/// corner with a cell missing would not be the corner the neighbour draws.
pub fn cell_fan(
    lattice: &SummaryLattice,
    cell: (i32, i32),
    frame: qrz::Qrz,
    height: impl Fn(i32, i32) -> Option<Ground>,
) -> Option<Fan> {
    let offsets = corner_offsets(lattice.scale as f32);
    let centre_of = |c: (i32, i32)| -> Vec2 {
        let (cq, cr) = lattice.cell_center(c);
        let (wx, wz) = flat_top_tile_center(cq - frame.q, cr - frame.r, 1.0);
        Vec2::new(wx, wz)
    };
    let centre_3d = |c: (i32, i32)| -> Option<Vec3> {
        let p = centre_of(c);
        Some(Vec3::new(p.x, height_y(height(c.0, c.1)?.above(0)), p.y))
    };
    let z = height(cell.0, cell.1)?;
    let centre = centre_of(cell);
    let centre_y = height_y(z.above(0));
    let mut corner_y = [0.0; 6];
    let mut corner_n = [Vec3::Y; 6];
    let mut corner_pos = [Vec3::ZERO; 6];
    for i in 0..6 {
        let [a, b] = CORNER_NEIGHBOURS[i];
        let na = (cell.0 + a.0, cell.1 + a.1);
        let nb = (cell.0 + b.0, cell.1 + b.1);
        let cells = [Some(z), Some(height(na.0, na.1)?), Some(height(nb.0, nb.1)?)];
        let cz = own_corner_z(cells, lattice.scale)?;
        corner_y[i] = height_y(cz);
        corner_pos[i] = Vec3::new(centre.x + offsets[i].x, corner_y[i], centre.y + offsets[i].y);
        corner_n[i] = corner_normal([centre_3d(cell), centre_3d(na), centre_3d(nb)]);
    }
    let centre_n = centre_normal(Vec3::new(centre.x, centre_y, centre.y), corner_pos);
    Some(Fan { centre, centre_y, corner_y, centre_n, corner_n })
}

/// A cell of a level above the tiles as it is drawn: its one vertex, at
/// its centre in XZ from the centre of the frame's tile, its height in
/// world Y before the level's depth bias, and its normal.
#[derive(Clone, Copy)]
pub struct Post {
    pub at: Vec2,
    pub y: f32,
    pub n: Vec3,
}

/// The post of `cell` on `lattice` from a height lookup over it, in the
/// frame of tile `frame`, exact however far out as [`cell_fan`] is. Its
/// normal is that of the six triangles meeting at it, so None while the
/// cell or one of its six neighbours is absent.
pub fn cell_post(
    lattice: &SummaryLattice,
    cell: (i32, i32),
    frame: qrz::Qrz,
    height: impl Fn(i32, i32) -> Option<Ground>,
) -> Option<Post> {
    let stands = |c: (i32, i32)| -> Option<Vec3> {
        let (cq, cr) = lattice.cell_center(c);
        let (wx, wz) = flat_top_tile_center(cq - frame.q, cr - frame.r, 1.0);
        Some(Vec3::new(wx, height_y(height(c.0, c.1)?.above(0)), wz))
    };
    let centre = stands(cell)?;
    let mut ring = [Vec3::ZERO; 6];
    for (i, [d, _]) in CORNER_NEIGHBOURS.into_iter().enumerate() {
        ring[i] = stands((cell.0 + d.0, cell.1 + d.1))?;
    }
    Some(Post { at: centre.xz(), y: centre.y, n: centre_normal(centre, ring) })
}

/// A level's drawn surface from a height lookup over its lattice, made as
/// it is read: what a vertex morphs toward at the level below, and what
/// stands on the level at its own. The tiles' is their fans; a level's
/// above them the triangle of the three posts about the point, so a vertex
/// morphed onto it lands where that level's triangles are drawn.
/// Read in the frame of a tile, as the region's own vertices are.
pub struct LevelSurface<'a> {
    lattice: SummaryLattice,
    frame: qrz::Qrz,
    height: &'a dyn Fn(i32, i32) -> Option<Ground>,
    fans: HashMap<(i32, i32), Option<Fan>>,
    posts: HashMap<(i32, i32), Option<Post>>,
}

impl<'a> LevelSurface<'a> {
    pub fn new(radius: u32, frame: qrz::Qrz, height: &'a dyn Fn(i32, i32) -> Option<Ground>) -> Self {
        LevelSurface { lattice: summary_lattice(radius), frame, height, fans: HashMap::new(), posts: HashMap::new() }
    }

    /// The post of a cell of a level above the tiles, read once across a
    /// build.
    pub fn post(&mut self, cell: (i32, i32)) -> Option<Post> {
        let (lattice, frame, height) = (&self.lattice, self.frame, self.height);
        *self.posts.entry(cell).or_insert_with(|| cell_post(lattice, cell, frame, height))
    }

    /// Height (world Y, before any bias) and normal at `xz` from the
    /// centre of the frame's tile. None while a cell the surface there
    /// reads is absent. A level above the tiles stands no face, so a point
    /// on an edge between two cells reads the same from either; on a
    /// tile's wall it reads the tile it falls to.
    pub fn at(&mut self, xz: Vec2) -> Option<(f32, Vec3)> {
        let cell = self.lattice.cell_from((self.frame.q, self.frame.r), xz);
        if self.lattice.scale > 1 {
            // The cell's centre and the two neighbours' the point lies
            // between: neighbour k stands at 60k − 30 degrees from +x.
            let c = self.post(cell)?;
            let d = xz - c.at;
            if d.length_squared() < 1e-12 {
                return Some((c.y, c.n));
            }
            let k = ((d.y.atan2(d.x).to_degrees() + 30.0) / 60.0).floor().rem_euclid(6.0) as usize;
            let (da, db) = (CORNER_NEIGHBOURS[k][0], CORNER_NEIGHBOURS[(k + 1) % 6][0]);
            let a = self.post((cell.0 + da.0, cell.1 + da.1))?;
            let b = self.post((cell.0 + db.0, cell.1 + db.1))?;
            let (ea, eb) = (a.at - c.at, b.at - c.at);
            let det = ea.x * eb.y - ea.y * eb.x;
            let u = (d.x * eb.y - d.y * eb.x) / det;
            let v = (ea.x * d.y - ea.y * d.x) / det;
            let y = c.y + u * (a.y - c.y) + v * (b.y - c.y);
            let n = c.n * (1.0 - u - v) + a.n * u + b.n * v;
            return Some((y, n.normalize_or(Vec3::Y)));
        }
        let (lattice, frame, height) = (&self.lattice, self.frame, self.height);
        let fan = self
            .fans
            .entry(cell)
            .or_insert_with(|| cell_fan(lattice, cell, frame, height))
            .as_ref()?;
        let ((i, j), w) = fan_weights(xz, fan.centre, lattice.scale as f32);
        let y = w.x * fan.centre_y + w.y * fan.corner_y[i] + w.z * fan.corner_y[j];
        let n = w.x * fan.centre_n + w.y * fan.corner_n[i] + w.z * fan.corner_n[j];
        Some((y, n.normalize_or(Vec3::Y)))
    }
}

/// A region of a level above the tiles: a vertex at the centre of each of
/// its cells, and to each cell the two triangles between it and the cells
/// a step along q, along r and between the two, so every triangle of the
/// lattice is one region's. A curtain hangs from each edge on the rim,
/// following its vertices' targets. `wet`, where given, says how each
/// summary stands to its water, and every vertex then says how far under
/// water its ground stands ([`SummaryMeshResult::under`]): one standing
/// under its water by [`PAINTED_DEPTH`], and so one water crosses on its
/// own ground: that water is its own, a stream narrower than it, and is
/// held to no level of the wider water beside it, which it may stand
/// above. A dry one is held against the mean surface of those beside it
/// standing under theirs, so a bank is over the water at its foot, and
/// where none does it is under as the others are, so a stream runs on
/// between the summaries it crosses and those it does not. None until every
/// cell a vertex stands on and the ring about each is there, and the
/// coarser cells its targets read.
fn build_level_region(
    radius: u32,
    region_key: MeshRegionKey,
    height: &dyn Fn(i32, i32) -> Option<Ground>,
    coarse: Option<&dyn Fn(i32, i32) -> Option<Ground>>,
    canopy: Option<&dyn Fn(i32, i32) -> Option<[Canopy; PARTS]>>,
    wet: Option<&dyn Fn(i32, i32) -> Option<Painted>>,
) -> Option<SummaryMeshResult> {
    let origin = region_key.origin();
    let bias = level_depth_bias(radius);
    let mut own = LevelSurface::new(radius, origin, height);
    let mut coarse = coarse.map(|height| {
        LevelSurface::new(coarser_level(radius).expect("a level with a coarser one"), origin, height)
    });

    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut coarse_attr: Vec<[f32; 4]> = Vec::new();
    let mut canopy_attr: Vec<[f32; 4]> = Vec::new();
    let mut under: Vec<[f32; 2]> = Vec::new();
    // The water's surface over a cell standing under it, world Y before
    // any bias: nothing over any other, and unknown while the cell is not
    // there.
    let surface = |wet: &dyn Fn(i32, i32) -> Option<Painted>, c: (i32, i32)| -> Option<Option<f32>> {
        Some(if wet(c.0, c.1)? == Painted::Under { Some(height_y(height(c.0, c.1)?.above(0)) + PAINTED_DEPTH) } else { None })
    };
    let mut index: HashMap<(i32, i32), u32> = HashMap::new();
    let mut tris: Vec<[u32; 3]> = Vec::new();
    for cell in mesh_region_lattice().tiles_in_cell((region_key.mn, region_key.mm)) {
        let mut at = [0u32; 4];
        for (k, (dq, dr)) in [(0, 0), (0, 1), (1, 0), (1, -1)].into_iter().enumerate() {
            let c = (cell.0 + dq, cell.1 + dr);
            if let Some(&i) = index.get(&c) {
                at[k] = i;
                continue;
            }
            let post = own.post(c)?;
            let p = Vec3::new(post.at.x, post.y - bias, post.at.y);
            let (ty, tn) = match coarse.as_mut() {
                Some(surface) => {
                    let (y, n) = surface.at(post.at)?;
                    (y - bias, n)
                }
                None => (p.y, post.n),
            };
            positions.push(p.to_array());
            normals.push(post.n.to_array());
            coarse_attr.push([tn.x, tn.y, tn.z, ty]);
            if let Some(canopy) = canopy {
                canopy_attr.push(canopy_vertex(&canopy(c.0, c.1)?));
            }
            if let Some(wet) = wet {
                let over = match surface(wet, c)? {
                    Some(own) => own,
                    None if wet(c.0, c.1)? == Painted::Crossed => post.y + PAINTED_DEPTH,
                    None => {
                        let (mut sum, mut count) = (0.0, 0);
                        for [d, _] in CORNER_NEIGHBOURS {
                            if let Some(beside) = surface(wet, (c.0 + d.0, c.1 + d.1))? {
                                sum += beside;
                                count += 1;
                            }
                        }
                        if count > 0 { sum / count as f32 } else { post.y + PAINTED_DEPTH }
                    }
                };
                under.push([over - post.y, 0.0]);
            }
            at[k] = (positions.len() - 1) as u32;
            index.insert(c, at[k]);
        }
        let [here, south, east, north] = at;
        tris.push([here, south, east]);
        tris.push([here, east, north]);
    }

    let sides = |t: &[u32; 3]| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])];
    let edges: HashSet<(u32, u32)> = tris.iter().flat_map(sides).collect();
    let mut indices: Vec<u32> = tris.iter().flatten().copied().collect();
    for (u, v) in tris.iter().flat_map(sides) {
        // An edge no other triangle runs back along is on the rim.
        if edges.contains(&(v, u)) {
            continue;
        }
        let (top0, top1) = (Vec3::from_array(positions[v as usize]), Vec3::from_array(positions[u as usize]));
        let (ty0, ty1) = (coarse_attr[v as usize][3], coarse_attr[u as usize][3]);
        let outward = (top1 - top0).normalize_or_zero().cross(Vec3::NEG_Y).normalize_or_zero();
        let n = if outward.length_squared() > 0.5 { outward } else { Vec3::Z };
        let drop = Vec3::Y * CURTAIN_DEPTH_WU;
        let base = positions.len() as u32;
        for (p, ty) in [(top0, ty0), (top1, ty1), (top1 - drop, ty1 - CURTAIN_DEPTH_WU), (top0 - drop, ty0 - CURTAIN_DEPTH_WU)] {
            positions.push(p.to_array());
            normals.push(n.to_array());
            coarse_attr.push([n.x, n.y, n.z, ty]);
            if canopy.is_some() {
                canopy_attr.push([0.0; 4]);
            }
            if wet.is_some() {
                under.push([-common::grid::RISE, 0.0]);
            }
        }
        indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    Some(SummaryMeshResult {
        tri_count: indices.len() as u32 / 3,
        positions,
        normals,
        coarse: coarse_attr,
        canopy: canopy_attr,
        under,
        falls: Vec::new(),
        courses: Vec::new(),
        indices,
        fall_indices: Vec::new(),
    })
}

/// Build a mesh region at `radius` from a height lookup over that level's
/// lattice: `height(sq, sr)` is the cell's ground, or None while its data
/// is absent. At r = 0 the lattice coordinates are tile coordinates. `coarse`
/// is the same lookup over the next coarser level, which every vertex's
/// morph target is read from; None at the coarsest level.

/// `canopy`, where given, is the same lookup for the canopy over a cell,
/// carried per vertex: a level that colours its ground by what stands on
/// it rather than standing it. `wet`, where given, is how a summary stands
/// to its water, for a level above the tiles that paints its water on its
/// ground ([`SummaryMeshResult::under`]).
///
/// The tiles are built as fans here; a level above them by
/// [`build_level_region`], a vertex to a cell.
///
/// Built only once every cell of the region and of the ring around it has a
/// height — the ring is what the perimeter corners are made of, and a
/// level above the tiles reads the ring about that for its normals — and
/// every coarser cell a vertex's target reads has one, and then final:
/// heights are durable. A canopy is not, since players fell what its
/// samples hold, and the caller builds a region again when one it read
/// is revised.
/// Returns None until then. Producers cover one region ring more than
/// consumers build, and the coarser level over every band
/// (`visible_lod_regions`), so what a needed region waits on always arrives.
pub fn build_summary_mesh_region(
    radius: u32,
    region_key: MeshRegionKey,
    height: &dyn Fn(i32, i32) -> Option<Ground>,
    coarse: Option<&dyn Fn(i32, i32) -> Option<Ground>>,
    canopy: Option<&dyn Fn(i32, i32) -> Option<[Canopy; PARTS]>>,
    wet: Option<&dyn Fn(i32, i32) -> Option<Painted>>,
) -> Option<SummaryMeshResult> {
    if radius > 0 {
        return build_level_region(radius, region_key, height, coarse, canopy, wet);
    }
    let lattice = summary_lattice(radius);
    let region_lat = mesh_region_lattice();
    let region_id = (region_key.mn, region_key.mm);

    let origin = region_key.origin();

    // Heights for the region and its ring — the ring only feeds corners.
    let region_cells: Vec<(i32, i32)> = region_lat.tiles_in_cell(region_id).collect();
    let region_set: HashSet<(i32, i32)> = region_cells.iter().copied().collect();
    let mut heights: HashMap<(i32, i32), Ground> = HashMap::new();
    let mut canopies: HashMap<(i32, i32), [f32; 4]> = HashMap::new();
    for &(sq, sr) in &region_cells {
        for (dq, dr) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)] {
            let cell = (sq + dq, sr + dr);
            if heights.contains_key(&cell) {
                continue;
            }
            heights.insert(cell, height(cell.0, cell.1)?);
            if let Some(canopy) = canopy {
                canopies.insert(cell, canopy_vertex(&canopy(cell.0, cell.1)?));
            }
        }
    }

    let bias = level_depth_bias(radius);
    let offsets = corner_offsets(lattice.scale as f32);
    let mut coarse = coarse.map(|height| {
        LevelSurface::new(coarser_level(radius).expect("a level with a coarser one"), origin, height)
    });
    // The morph target of a vertex at `p` with normal `n`: the coarser
    // surface there, in this level's frame, or the vertex itself. The
    // coarser level stands no face, so both ends of a tile's wall land on
    // one height and the wall closes as it morphs.
    let mut target = |p: Vec3, n: Vec3| -> Option<(f32, Vec3)> {
        match coarse.as_mut() {
            Some(c) => c.at(p.xz()).map(|(y, n)| (y - bias, n)),
            None => Some((p.y, n)),
        }
    };

    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut coarse_attr: Vec<[f32; 4]> = Vec::new();
    let mut canopy_attr: Vec<[f32; 4]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    // A corner vertex is shared by the cells that hold the same height
    // there: all of them, but where the corner rule leaves the tiles a wall.
    let mut corner_index: HashMap<((i32, i32), u32), u32> = HashMap::new();
    let span = lattice.scale;

    let mut push = |p: Vec3, n: Vec3, target: (f32, Vec3), canopy: [f32; 4]| -> u32 {
        let (ty, tn) = target;
        positions.push([p.x, p.y, p.z]);
        normals.push([n.x, n.y, n.z]);
        coarse_attr.push([tn.x, tn.y, tn.z, ty]);
        if !canopies.is_empty() {
            canopy_attr.push(canopy);
        }
        (positions.len() - 1) as u32
    };
    let canopy_of = |cell: (i32, i32)| canopies.get(&cell).copied().unwrap_or([0.0; 4]);

    for &cell in &region_cells {
        let fan = cell_fan(&lattice, cell, origin, |q, r| heights.get(&(q, r)).copied())
            .expect("region and ring heights are present");
        let centre_canopy = canopy_of(cell);

        let mut corner_pos = [Vec3::ZERO; 6];
        let mut corner_target = [(0.0, Vec3::Y); 6];
        let mut corner_idx = [0u32; 6];
        for i in 0..6 {
            let p = Vec3::new(fan.centre.x + offsets[i].x, fan.corner_y[i] - bias, fan.centre.y + offsets[i].y);
            corner_pos[i] = p;
            corner_target[i] = target(p, fan.corner_n[i])?;
            let id = (canonical_vertex_id(cell.0, cell.1, i), fan.corner_y[i].to_bits());
            corner_idx[i] = *corner_index.entry(id).or_insert_with(|| {
                let [a, b] = CORNER_NEIGHBOURS[i];
                let (ca, cb) = (canopy_of((cell.0 + a.0, cell.1 + a.1)), canopy_of((cell.0 + b.0, cell.1 + b.1)));
                let corner_canopy = std::array::from_fn(|c| (centre_canopy[c] + ca[c] + cb[c]) / 3.0);
                push(p, fan.corner_n[i], corner_target[i], corner_canopy)
            });
        }

        let centre_pos = Vec3::new(fan.centre.x, fan.centre_y - bias, fan.centre.y);
        let ci = push(centre_pos, fan.centre_n, target(centre_pos, fan.centre_n)?, centre_canopy);
        for i in 0..6 {
            let j = (i + 1) % 6;
            indices.extend([ci, corner_idx[j], corner_idx[i]]);
        }

        // Walls: down each edge to a neighbour whose own corners there
        // stand lower, from this cell's corners to the neighbour's. Top
        // and foot land on the one coarser height under them.
        {
            let z = heights[&cell];
            for i in 0..6 {
                let j = (i + 1) % 6;
                let d = CORNER_NEIGHBOURS[i][0];
                let facing = (cell.0 + d.0, cell.1 + d.1);
                let (Some(&zd), Some(&zi), Some(&zj)) = (
                    heights.get(&facing),
                    heights.get(&(cell.0 + CORNER_NEIGHBOURS[i][1].0, cell.1 + CORNER_NEIGHBOURS[i][1].1)),
                    heights.get(&(cell.0 + CORNER_NEIGHBOURS[j][0].0, cell.1 + CORNER_NEIGHBOURS[j][0].1)),
                ) else {
                    continue;
                };
                // The neighbour's own heights at this edge's two corners: it
                // is the first sharer of corner i and the second of corner j.
                let low_i = own_corner_z([Some(zd), Some(z), Some(zi)], span)?;
                let low_j = own_corner_z([Some(zd), Some(zj), Some(z)], span)?;
                let (top0, top1) = (corner_pos[i], corner_pos[j]);
                let (foot0, foot1) = (height_y(low_i) - bias, height_y(low_j) - bias);
                let (over0, over1) = (top0.y > foot0 + 1e-4, top1.y > foot1 + 1e-4);
                if !over0 && !over1 {
                    continue;
                }
                // An end the neighbour stands over is the neighbour's wall
                // to draw: this one closes on its own corner there.
                let bot0 = if over0 { Vec3::new(top0.x, foot0, top0.z) } else { top0 };
                let bot1 = if over1 { Vec3::new(top1.x, foot1, top1.z) } else { top1 };
                let outward = (top1 - top0).normalize_or_zero().cross(Vec3::NEG_Y).normalize_or_zero();
                let n = if outward.length_squared() > 0.5 { outward } else { Vec3::Z };
                let (ty0, ty1) = (corner_target[i].0, corner_target[j].0);
                let base = push(top0, n, (ty0, n), centre_canopy);
                push(top1, n, (ty1, n), centre_canopy);
                push(bot1, n, (ty1, n), centre_canopy);
                push(bot0, n, (ty0, n), centre_canopy);
                indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }

        // Curtains under edges facing the ring: cells this mesh does not build.
        // (i, i+1) faces the first neighbour listed for corner i. A curtain
        // hangs from its corners' targets too, so it follows a morphed edge.
        for i in 0..6 {
            let d = CORNER_NEIGHBOURS[i][0];
            let facing = (cell.0 + d.0, cell.1 + d.1);
            if region_set.contains(&facing) {
                continue;
            }
            let j = (i + 1) % 6;
            let (top0, top1) = (corner_pos[i], corner_pos[j]);
            let (bot0, bot1) = (top0 - Vec3::Y * CURTAIN_DEPTH_WU, top1 - Vec3::Y * CURTAIN_DEPTH_WU);
            let outward = (top1 - top0).normalize_or_zero().cross(Vec3::NEG_Y).normalize_or_zero();
            let n = if outward.length_squared() > 0.5 { outward } else { Vec3::Z };
            let (ty0, ty1) = (corner_target[i].0, corner_target[j].0);
            let base = push(top0, n, (ty0, n), [0.0; 4]);
            push(top1, n, (ty1, n), [0.0; 4]);
            push(bot1, n, (ty1 - CURTAIN_DEPTH_WU, n), [0.0; 4]);
            push(bot0, n, (ty0 - CURTAIN_DEPTH_WU, n), [0.0; 4]);
            indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }

    Some(SummaryMeshResult {
        tri_count: indices.len() as u32 / 3,
        positions,
        normals,
        coarse: coarse_attr,
        canopy: canopy_attr,
        under: Vec::new(),
        falls: Vec::new(),
        courses: Vec::new(),
        indices,
        fall_indices: Vec::new(),
    })
}

/// How far a region's parts reach from its centre along either axis of the
/// finer lattice: the region's cells and the ring around them, a width a
/// cell, and a part's own offset, two finer steps at most.
pub const PARTS_LAYER_HALF: i32 = 3 * (crate::summary::MESH_REGION_RADIUS as i32 + 1) + 2;

/// The side of a region's parts layer, in texels.
pub const PARTS_LAYER_SIDE: u32 = 2 * PARTS_LAYER_HALF as u32 + 1;

/// The bit of a part's texel set where the part stands under water, above
/// its canopy's, which take fifteen.
pub const PART_WET: u16 = 1 << 15;

/// A region's parts as the terrain shader reads them: a square of
/// [`PARTS_LAYER_SIDE`] texels, row by row, one to a point of the finer
/// lattice, with the region's centre tile at the middle. Every part of the
/// region's cells and of the ring around them holds its canopy's bits and
/// [`PART_WET`] at the point its tile stands on, where the axial offset
/// from the centre, over the finer step, is the texel's column and row off
/// the middle; every other texel is bare and dry. The ring is there
/// because a fragment at the region's edge reads the parts of the cell
/// across it. None until every one of those cells is there, and at a
/// radius whose width does not divide into thirds, whose parts stand on no
/// finer lattice. The last level wears its wood but never its water, which
/// is narrower than a pixel there.
pub fn parts_layer(
    radius: u32,
    region_key: MeshRegionKey,
    cells: &dyn Fn(i32, i32) -> Option<SummaryCell>,
) -> Option<Vec<u16>> {
    let lattice = summary_lattice(radius);
    if lattice.scale % 3 != 0 {
        return None;
    }
    let step = lattice.scale / 3;
    let wears_water = coarser_level(radius).is_some();
    let centre = mesh_region_lattice().cell_center((region_key.mn, region_key.mm));
    let (cq, cr) = lattice.cell_center(centre);
    let side = PARTS_LAYER_SIDE as i32;
    let mut layer = vec![0u16; (side * side) as usize];
    let reach = crate::summary::MESH_REGION_RADIUS as i32 + 1;
    for dq in -reach..=reach {
        for dr in (-reach).max(-dq - reach)..=reach.min(-dq + reach) {
            let cell = (centre.0 + dq, centre.1 + dr);
            let summary = cells(cell.0, cell.1)?;
            let (tq, tr) = lattice.cell_center(cell);
            for (part, (oq, or)) in common::summary::part_offsets(radius).into_iter().enumerate() {
                let column = (tq - cq + oq) / step + PARTS_LAYER_HALF;
                let row = (tr - cr + or) / step + PARTS_LAYER_HALF;
                let wet = if wears_water && summary.wet & (1 << part) != 0 { PART_WET } else { 0 };
                layer[(row * side + column) as usize] = summary.canopy[part].bits() | wet;
            }
        }
    }
    Some(layer)
}

/// How far out over the water it lands on a fall's foam reaches, in world
/// units for each it fell, and the furthest any reaches, in cells: what a
/// region reads past its own cells to know of falls beside it.
pub const FOAM_REACH: f32 = 0.8;
pub const FOAM_CELLS: i32 = 2;

/// How far beyond its corners a water face lands where the water drops past
/// its edge, in cells: off the plane of the ground's own face under that
/// edge, so the two never fight for the same pixels.
pub const DROP_OFFSET: f32 = 0.05;

/// Build the water of a mesh region at `radius`: a fan over every cell
/// with water, from its surface at its centre to its corners, each met
/// with the water of the cells sharing it by the corner rule as the
/// ground's are, so a river slopes from one level to the next and stands
/// a face only where it falls further than that; and a face down each edge
/// where what lies beyond is lower than the surface, the neighbour's water
/// or, where it is dry, its ground: the surface carried out over the edge to a foot
/// [`DROP_OFFSET`] of a cell beyond each corner, toward the lower cells
/// about it, then straight down to that, so it stands in front of the
/// ground's face there, never in its plane, and every drop at one corner,
/// from whichever cell, hangs on the one vertical line at its foot. Where the ground beyond stands
/// at or over the surface it is the shore, and hides the water's edge
/// itself. Every face shades as the surface does, facing up, and every
/// vertex says how it stands by a fall ([`SummaryMeshResult::falls`]): a
/// face's how far down it and how high, a surface's how much of a fall
/// landing near it reaches it, spreading out from where the water lands.
/// `running(sq, sr)` is the water over a cell, its surface and the way it
/// runs, `ground(sq, sr)` its ground, each None where unknown, and water
/// None where the cell is dry. Every vertex carries the way its water runs
/// ([`SummaryMeshResult::courses`]). Water at zero is not built: the sea is one plane drawn to the
/// horizon. Sinks by the level's depth bias with the ground, and is empty
/// where nothing is flooded.
pub fn build_water_mesh_region(
    radius: u32,
    region_key: MeshRegionKey,
    running: &dyn Fn(i32, i32) -> Option<common::grid::Water>,
    ground: &dyn Fn(i32, i32) -> Option<Ground>,
) -> SummaryMeshResult {
    let water = |q: i32, r: i32| running(q, r).map(|w| w.surface);
    // The way a cell's water runs, on the ground; nowhere where it is
    // still or dry.
    let way_of = |cell: (i32, i32)| running(cell.0, cell.1).and_then(|w| w.way()).map_or(Vec2::ZERO, |(x, z)| Vec2::new(x, z));
    let lattice = summary_lattice(radius);
    let region_lat = mesh_region_lattice();
    let region_id = (region_key.mn, region_key.mm);

    let origin = region_key.origin();

    let bias = level_depth_bias(radius);
    let offsets = corner_offsets(lattice.scale as f32);
    // A surface at a step lies between that step's ground and the one
    // below it: the tiles below the step are under it, the tiles at it dry.
    let surface_y = |z: f32| height_y(crate::surface::water_under(z, 0.0)) - bias;
    // A wet cell's own surface at a corner it shares with `others`: met
    // with what water they hold. None where the cell is dry.
    let own_at = |at: (i32, i32), others: [(i32, i32); 2]| -> Option<f32> {
        let own = water(at.0, at.1)?;
        own_corner_z([Some(own), water(others[0].0, others[0].1), water(others[1].0, others[1].1)], lattice.scale).map(surface_y)
    };
    // How far apart two heights at one corner are told: the same corner
    // met from two of its cells sums them in another order.
    const TOLD: f32 = 1e-4;
    let offset = DROP_OFFSET * lattice.scale as f32 * 3.0_f32.sqrt();

    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut fall_indices: Vec<u32> = Vec::new();
    let mut falls: Vec<[f32; 2]> = Vec::new();
    let mut courses: Vec<[f32; 2]> = Vec::new();
    let mut push = |positions: &mut Vec<[f32; 3]>, normals: &mut Vec<[f32; 3]>, falls: &mut Vec<[f32; 2]>, p: Vec3, fall: [f32; 2], way: Vec2| -> u32 {
        positions.push([p.x, p.y, p.z]);
        normals.push([0.0, 1.0, 0.0]);
        falls.push(fall);
        courses.push(way.to_array());
        (positions.len() - 1) as u32
    };

    // Where water lands from a fall, about the region and as far past it
    // as foam reaches: the corner it lands on, the surface there, and how
    // far it fell.
    let centre_of = |cell: (i32, i32)| {
        let (cq, cr) = lattice.cell_center(cell);
        let (x, z) = flat_top_tile_center(cq - origin.q, cr - origin.r, 1.0);
        Vec2::new(x, z)
    };
    let mut near: HashSet<(i32, i32)> = region_lat.tiles_in_cell(region_id).collect();
    for _ in 0..FOAM_CELLS {
        let edge: Vec<(i32, i32)> = near.iter().flat_map(|&(q, r)| [(1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)].map(|(dq, dr)| (q + dq, r + dr))).collect();
        near.extend(edge);
    }
    let mut landings: Vec<(Vec2, f32, f32)> = Vec::new();
    for &cell in &near {
        if water(cell.0, cell.1).is_none_or(|w| w.z <= 0) {
            continue;
        }
        for k in 0..6 {
            let [a, b] = CORNER_NEIGHBOURS[k];
            let (a, b) = ((cell.0 + a.0, cell.1 + a.1), (cell.0 + b.0, cell.1 + b.1));
            let Some(mine) = own_at(cell, [a, b]) else { continue };
            let fell = [own_at(a, [cell, b]), own_at(b, [cell, a])].into_iter().flatten().map(|top| top - mine).fold(0.0, f32::max);
            if fell > TOLD {
                landings.push((centre_of(cell) + offsets[k], mine, fell));
            }
        }
    }
    // How much of a fall reaches a point of a surface: of those landing no
    // lower than it, the most, each whole where it lands and none past its
    // reach.
    let furthest = FOAM_CELLS as f32 * lattice.scale as f32 * 3.0_f32.sqrt();
    let foamed = |p: Vec3| -> f32 {
        landings
            .iter()
            .filter(|landing| p.y <= landing.1 + TOLD)
            .map(|&(at, _, fell)| fell * (1.0 - p.xz().distance(at) / (FOAM_REACH * fell).min(furthest)).max(0.0))
            .fold(0.0, f32::max)
    };

    for cell in region_lat.tiles_in_cell(region_id) {
        let Some(w) = water(cell.0, cell.1).filter(|w| w.z > 0) else { continue };
        let (cq, cr) = lattice.cell_center(cell);
        let (wx, wz) = flat_top_tile_center(cq - origin.q, cr - origin.r, 1.0);
        let y = surface_y(w.above(0));
        let way = way_of(cell);
        let ci = push(&mut positions, &mut normals, &mut falls, Vec3::new(wx, y, wz), [0.0, foamed(Vec3::new(wx, y, wz))], way);
        let corners: [Vec3; 6] = std::array::from_fn(|k| {
            let [a, b] = CORNER_NEIGHBOURS[k];
            let at = own_at(cell, [(cell.0 + a.0, cell.1 + a.1), (cell.0 + b.0, cell.1 + b.1)]).unwrap_or(y);
            Vec3::new(wx + offsets[k].x, at, wz + offsets[k].y)
        });
        let mut idx = [0u32; 6];
        for i in 0..6 {
            // The cells sharing the corner run between them there.
            let [a, b] = CORNER_NEIGHBOURS[i];
            let between = (way + way_of((cell.0 + a.0, cell.1 + a.1)) + way_of((cell.0 + b.0, cell.1 + b.1))).normalize_or_zero();
            idx[i] = push(&mut positions, &mut normals, &mut falls, corners[i], [0.0, foamed(corners[i])], between);
        }
        for i in 0..6 {
            let j = (i + 1) % 6;
            indices.extend([ci, idx[j], idx[i]]);
        }

        // The cells about corner k: this one, then the two it shares it with.
        let about = |k: usize| -> [(i32, i32); 3] {
            let [a, b] = CORNER_NEIGHBOURS[k];
            [cell, (cell.0 + a.0, cell.1 + a.1), (cell.0 + b.0, cell.1 + b.1)]
        };
        // A cell's top at a corner it shares with `others`, as it is drawn
        // there: its water's surface where it is wet, as it meets theirs;
        // else its ground's corner by the corner rule, as the ground's mesh
        // places it; over everything where unknown.
        let top_at = |at: (i32, i32), others: [(i32, i32); 2]| -> f32 {
            if let Some(top) = own_at(at, others) {
                return top;
            }
            let cells = [ground(at.0, at.1), ground(others[0].0, others[0].1), ground(others[1].0, others[1].1)];
            match cells {
                [Some(_), Some(_), Some(_)] => own_corner_z(cells, lattice.scale).map_or(f32::INFINITY, |z| height_y(z) - bias),
                _ => f32::INFINITY,
            }
        };
        // The three cells about corner k with their tops there, lowest
        // first, ties by position, alike from each of them.
        let ranked = |k: usize| -> [((i32, i32), f32); 3] {
            let [a, b, c] = about(k);
            let mut tops = [(a, top_at(a, [b, c])), (b, top_at(b, [a, c])), (c, top_at(c, [a, b]))];
            tops.sort_by(|x, y| x.1.total_cmp(&y.1).then(x.0.cmp(&y.0)));
            tops
        };
        // Where every drop at corner k lands, from whichever cell: beyond the
        // corner toward a quarter of the way from its lowest cell's centre to
        // its middle one's, by their tops there. That lies on the lower side
        // of every edge meeting there that water drops over.
        let foot = |k: usize| -> Vec3 {
            let [low, mid, _] = ranked(k);
            let centre = |at: (i32, i32)| {
                let (nq, nr) = lattice.cell_center(at);
                let (x, z) = flat_top_tile_center(nq - origin.q, nr - origin.r, 1.0);
                Vec2::new(x, z)
            };
            let toward = (centre(mid.0) + 3.0 * centre(low.0)) / 4.0 - corners[k].xz();
            let step = toward.normalize_or_zero() * offset;
            Vec3::new(corners[k].x + step.x, 0.0, corners[k].z + step.y)
        };
        let mut quad = |ps: [(Vec3, [f32; 2]); 4], face: bool| {
            let base = positions.len() as u32;
            for (p, fall) in ps {
                push(&mut positions, &mut normals, &mut falls, p, fall, way);
            }
            (if face { &mut fall_indices } else { &mut indices }).extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        };
        // Edge (i, i+1) faces the neighbour listed first for corner i and
        // second for corner i+1. Where what that neighbour shows at either
        // corner lies under the surface, the surface is carried out over the
        // edge to the foot of each corner it drops at, then straight down to
        // what is drawn there, corner by corner, so drops meeting at a corner
        // hang on one line and each reaches the ground beyond it.
        for i in 0..6 {
            let j = (i + 1) % 6;
            let (ai, aj) = (about(i), about(j));
            let beyond = [top_at(ai[1], [cell, ai[2]]), top_at(aj[2], [cell, aj[1]])];
            let (yi, yj) = (corners[i].y, corners[j].y);
            if beyond[0] >= yi - TOLD && beyond[1] >= yj - TOLD {
                continue;
            }
            let (low_i, low_j) = (beyond[0].min(yi), beyond[1].min(yj));
            let flat = |k: usize| Vec3::new(corners[k].x, 0.0, corners[k].z);
            let fi = if low_i < yi - TOLD { foot(i) } else { flat(i) };
            let fj = if low_j < yj - TOLD { foot(j) } else { flat(j) };
            let at = |f: Vec3, h: f32| f + Vec3::Y * h;
            let level = [0.0; 2];
            quad([(corners[i], level), (corners[j], level), (at(fj, yj), level), (at(fi, yi), level)], false);
            let (high_i, high_j) = (yi - low_i, yj - low_j);
            quad([(at(fi, yi), [0.0, high_i]), (at(fj, yj), [0.0, high_j]), (at(fj, low_j), [1.0, high_j]), (at(fi, low_i), [1.0, high_i])], true);
        }
    }

    // Water does not morph: it is drawn with a plain material and no cut.
    SummaryMeshResult {
        tri_count: (indices.len() + fall_indices.len()) as u32 / 3,
        positions,
        normals,
        coarse: Vec::new(),
        canopy: Vec::new(),
        under: Vec::new(),
        falls,
        courses,
        indices,
        fall_indices,
    }
}

/// The mesh regions of [`visible_mesh_regions_in_band_ungated`] that
/// overlap a loaded chunk: one whose centre summary, or one of the six
/// summaries round it, stands on a tile in `loaded_chunks`.
pub fn visible_mesh_regions_in_band(
    r: u32,
    camera_wx: f32,
    camera_wz: f32,
    inner_wu: f32,
    outer_wu: f32,
    loaded_chunks: &HashSet<ChunkId>,
) -> HashSet<MeshRegionKey> {
    let summary_lat = summary_lattice(r);
    let region_lat = mesh_region_lattice();
    let loaded = |cell: (i32, i32)| {
        let (cq, cr) = summary_lat.cell_center(cell);
        loaded_chunks.contains(&chunk::loc_to_chunk(qrz::Qrz { q: cq, r: cr, z: 0 }))
    };
    visible_mesh_regions_in_band_ungated(r, camera_wx, camera_wz, inner_wu, outer_wu)
        .into_iter()
        .filter(|key| {
            let centre = region_lat.cell_center((key.mn, key.mm));
            [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)]
                .into_iter()
                .any(|(dq, dr)| loaded((centre.0 + dq, centre.1 + dr)))
        })
        .collect()
}

/// Lattice steps a region search must reach from the camera's region to
/// hold every region whose centre lies within `outer_wu`: a region at k
/// steps is at least k · spacing · √3/2 away, the lattice's inradius
/// direction, and the camera stands anywhere in its own region.
fn search_steps(r: u32, outer_wu: f32) -> i32 {
    let step = crate::summary::mesh_region_spacing_wu(r) * 3.0_f32.sqrt() / 2.0;
    ((outer_wu / step).ceil() as i32 + 2).min(60)
}

/// Enumerate mesh regions within a distance band, whether or not their
/// tiles are loaded: those whose centres lie within `[inner_wu, outer_wu]`
/// of the camera at `camera_wx/wz` in the XZ plane. The remote summary
/// bands take this, their data coming from the server, not local tiles;
/// `visible_mesh_regions_in_band` gates it on the loaded chunks.
pub fn visible_mesh_regions_in_band_ungated(
    r: u32,
    camera_wx: f32,
    camera_wz: f32,
    inner_wu: f32,
    outer_wu: f32,
) -> HashSet<MeshRegionKey> {
    let summary_lat = summary_lattice(r);
    let region_lat = mesh_region_lattice();

    // Convert camera world position to tile coordinates using flat-top inverse,
    // then to summary-lattice coordinates, then to mesh-region lattice.
    // Flat-top: x = 1.5*q, z = sqrt(3)/2*q + sqrt(3)*r
    // Inverse: q = x/1.5, r = (z - sqrt(3)/2*q) / sqrt(3)
    let cam_q = camera_wx as f64 / 1.5;
    let cam_r = (camera_wz as f64 - cam_q * 3.0_f64.sqrt() / 2.0) / 3.0_f64.sqrt();
    let cam_sq = (cam_q / summary_lat.scale as f64).round() as i32;
    let cam_sr = (cam_r / summary_lat.scale as f64).round() as i32;
    let cam_region = region_lat.cell_id(cam_sq, cam_sr);

    let sr = search_steps(r, outer_wu);
    let mut regions = HashSet::new();
    for dn in -sr..=sr {
        let dm_min = (-sr).max(-dn - sr);
        let dm_max = sr.min(-dn + sr);
        for dm in dm_min..=dm_max {
            let mn = cam_region.0 + dn;
            let mm = cam_region.1 + dm;

            let region_center = region_lat.cell_center((mn, mm));
            let (scq, scr) = summary_lat.cell_center(region_center);
            let (rwx, rwz) = flat_top_tile_center(scq, scr, 1.0);
            let dx = rwx - camera_wx;
            let dz = rwz - camera_wz;
            let dist = (dx * dx + dz * dz).sqrt();

            if dist < inner_wu || dist > outer_wu {
                continue;
            }

            regions.insert(MeshRegionKey { r, mn, mm });
        }
    }

    regions
}

/// Whether every chunk a region stands on has been streamed. A region's
/// ground can come from the summaries the producers send, which reach
/// past the tiles, but the trees on it come from the map's own covers, so
/// a region built before its tiles arrived stands none. The disc is the
/// region's footprint rounded out to whole chunks, so it never calls a
/// region ready while a tile under it is still missing.
pub fn region_tiles_loaded(key: MeshRegionKey, loaded_chunks: &HashSet<ChunkId>) -> bool {
    use crate::summary::{mesh_region_extent_wu, summary_width_wu};
    let centre = chunk::loc_to_chunk(key.origin());
    let reach = mesh_region_extent_wu(key.r) / 3.0_f32.sqrt() + summary_width_wu(key.r);
    let radius = (reach / (chunk::CHUNK_EXTENT_WU * chunk::APOTHEM_FACTOR)).ceil() as u8;
    chunk::calculate_visible_chunks(centre, radius).iter().all(|c| loaded_chunks.contains(c))
}

/// Collect visible mesh regions across all bands for the server's producer:
/// everything beyond the local-data boundary, plus regions whose footprint
/// straddles it.

/// `local_boundary_wu` is the extent the consumer's Map can serve:
/// FIXED_STREAM_RADIUS_WU.

/// Straddling matters: a region centered just inside the boundary has
/// summaries beyond it whose tiles the Map can never resolve — the producer
/// covers those. Values agree with Map-computed ones because every producer
/// uses the same 7-sample rule over the same elevation field.

/// The consumer builds a region only once its ring has heights too, so the
/// producer covers one region ring more than the consumer needs at both
/// ends of every band — without it, the horizon shell and the regions just
/// inside the boundary would wait forever.
///
/// `margin_rings` widens every band's reach by that many region rings:
/// none for what is sent, one for what is kept, so a region sent at the
/// edge is not taken back as the player steps back over it.
/// Every far region the server streams a player whose tile's centre is
/// `(wx, wz)`: each band's regions past the tiles, and from the tiles'
/// band out the regions under them too, which the finer levels morph onto.
/// A summary is the water layer's cell, which no client reads from its tiles.
/// `margin_rings` as [`visible_lod_regions`] takes it. The server sends by
/// it and the client counts what is still to come by it.
pub fn streamed_regions(wx: f32, wz: f32, margin_rings: u32) -> HashSet<MeshRegionKey> {
    let bands = crate::summary::compute_active_bands(crate::summary::reach_wu());
    let mut set = visible_lod_regions(&bands, wx, wz, crate::chunk::FIXED_STREAM_APOTHEM_WU, margin_rings);
    set.extend(visible_lod_regions(&bands, wx, wz, 0.0, margin_rings).into_iter().filter(|rk| rk.r >= crate::summary::LOD_LEVELS[1]));
    set
}

pub fn visible_lod_regions(
    bands: &[Band],
    cam_wx: f32,
    cam_wz: f32,
    local_boundary_wu: f32,
    margin_rings: u32,
) -> HashSet<MeshRegionKey> {
    use crate::summary::{mesh_region_extent_wu, mesh_region_spacing_wu, summary_width_wu};
    let circum = |r: u32| mesh_region_extent_wu(r) / 3.0_f32.sqrt();
    let mut out = HashSet::new();
    for band in bands {
        let half_extent = 0.5 * mesh_region_extent_wu(band.r);
        let ring = mesh_region_spacing_wu(band.r);
        let margin = margin_rings as f32 * ring;
        // Every region whose footprint touches the band is produced, as
        // the consumer enumerates them: a region centred just outside an
        // edge still has summaries inside it, and membership by centre
        // alone would leave it to no band.
        let (win_inner, win_outer) = ((band.inner_wu - crate::summary::LEAD_WU).max(0.0), band.outer_wu + crate::summary::LEAD_WU);
        let outer = win_outer + half_extent + ring + margin;
        // A band whose regions and rings cannot reach past the local
        // boundary is fully consumer-owned (Map-computed).
        if outer > local_boundary_wu {
            let inner = (win_inner - half_extent - margin).max(local_boundary_wu) - ring;
            out.extend(visible_mesh_regions_in_band_ungated(
                band.r, cam_wx, cam_wz, inner.max(0.0), outer,
            ));
        }

        // The coarser level over the band: a region built at this level
        // reads, for its morph targets, the coarser cell under each of its
        // vertices, that cell's ring, the ring about that, which the
        // ring's normals read, and one more, which says where a bank among
        // those is drawn at the water's floor. A region's centre lies up to
        // half its extent past the window and its vertices a circumradius
        // past that; the cell under a vertex reaches its outer radius past
        // it, each ring one summary more, and the region holding the cell a
        // circumradius again.
        let Some(c) = coarser_level(band.r) else { continue };
        let cell_reach = summary_lattice(c).scale as f32 + 3.0 * summary_width_wu(c);
        let reach = half_extent + circum(band.r) + cell_reach + circum(c) + margin;
        let outer_c = win_outer + reach;
        if outer_c <= local_boundary_wu { continue; }
        let inner_c = (win_inner - reach).max(local_boundary_wu) - mesh_region_spacing_wu(c);
        out.extend(visible_mesh_regions_in_band_ungated(
            c, cam_wx, cam_wz, inner_c.max(0.0), outer_c,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGION: MeshRegionKey = MeshRegionKey { r: 1, mn: 0, mm: 0 };

    /// The world vector of a region's origin tile.
    fn origin_of(key: MeshRegionKey) -> Vec3 {
        let o = key.origin();
        let (x, z) = flat_top_tile_center(o.q, o.r, 1.0);
        Vec3::new(x, 0.0, z)
    }

    /// The ground's vertices of the region `key` built, a curtain's left
    /// out, in world coordinates.
    fn fan_vertices(key: MeshRegionKey, result: &SummaryMeshResult) -> Vec<(Vec3, Vec3)> {
        let origin = origin_of(key);
        result
            .positions
            .iter()
            .zip(&result.normals)
            .map(|(p, n)| (Vec3::from_array(*p) + origin, Vec3::from_array(*n)))
            .filter(|(_, n)| n.y.abs() > 1e-3)
            .collect()
    }

    #[test]
    fn mesh_region_contains_271_summaries() {
        let region_lat = mesh_region_lattice();
        assert_eq!(region_lat.tiles_in_cell((0, 0)).count(), MESH_REGION_CELLS as usize);
    }

    /// Every region whose centre lies in the range is enumerated: the
    /// search reaches as many lattice steps as the range can hold along the
    /// lattice's shortest direction, at every level.
    #[test]
    fn region_search_reaches_every_centre_in_range() {
        let region_lat = mesh_region_lattice();
        for r in [0u32, 1, 4, 13, 40] {
            let summary_lat = summary_lattice(r);
            let outer = 10.4 * crate::summary::mesh_region_spacing_wu(r);
            let cam = (37.0, -91.0);
            let found = visible_mesh_regions_in_band_ungated(r, cam.0, cam.1, 0.0, outer);
            let mut expected = 0;
            for mn in -40..=40 {
                for mm in -40..=40 {
                    let (scq, scr) = summary_lat.cell_center(region_lat.cell_center((mn, mm)));
                    let (x, z) = flat_top_tile_center(scq, scr, 1.0);
                    if ((x - cam.0).powi(2) + (z - cam.1).powi(2)).sqrt() <= outer {
                        expected += 1;
                        assert!(found.contains(&MeshRegionKey { r, mn, mm }), "r={r} region ({mn},{mm}) in range but not found");
                    }
                }
            }
            assert_eq!(found.len(), expected, "r={r}");
        }
    }

    #[test]
    fn build_returns_none_when_no_data() {
        assert!(build_summary_mesh_region(1, REGION, &|_, _| None, None, None, None).is_none());
    }

    /// Water standing level is a flat fan over each flooded cell at its
    /// surface, half a step under the ground's height at that step, and
    /// the sea builds nothing; every face shades as the surface.
    #[test]
    fn water_is_flat_at_its_surface() {
        let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
        let unknown = |_: i32, _: i32| None;
        assert_eq!(build_water_mesh_region(0, key, &|_, _| None, &unknown).tri_count, 0);
        let sea = build_water_mesh_region(0, key, &|_, _| Some(0.into()), &unknown);
        assert_eq!(sea.tri_count, 0, "the sea is the plane's, not the region's");
        let built = build_water_mesh_region(0, key, &|q, r| ((q, r) == (0, 0)).then_some(common::grid::Water::from(4)), &|_, _| Some(Ground::level(9)));
        assert_eq!(built.tri_count, 6, "a fan, and nothing down an edge to a higher bank");
        let expect = height_y(4.0 - 0.5);
        assert!(built.positions.iter().all(|p| (p[1] - expect).abs() < 1e-4));
        assert!(built.normals.iter().all(|n| n[1] > 0.999), "every face shades as the surface");
        assert!(expect < height_y(4.0) && expect > height_y(3.0), "a surface at a step sits between that step's ground and the one below");
    }

    /// A face goes down each edge where what lies beyond is lower than the
    /// surface, to the lower water or the lower dry ground, landing beyond
    /// the edge, off the plane of the ground's face under it; faces
    /// dropping from one corner land at one foot; nothing goes down an edge
    /// to water or ground at or over the surface.
    #[test]
    fn water_drops_only_where_what_lies_beyond_is_lower() {
        let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
        // A cell at 6 beside a cell of water at 6, one of water at 4, out
        // of its reach, dry ground at 2, and dry ground at 6 all round
        // otherwise.
        let water = |q: i32, r: i32| match (q, r) {
            (0, 0) | (-1, 0) => Some(6.into()),
            (1, 0) => Some(4.into()),
            _ => None,
        };
        let ground = |q: i32, r: i32| Some(Ground::level(if (q, r) == (0, 1) { 2 } else { 6 }));
        let built = build_water_mesh_region(0, key, &water, &ground);
        // Three fans; from (0, 0) a drop to the lower water and one to the
        // lower ground; from (1, 0) one to that same lower ground, which
        // borders it too; from (-1, 0) none. A drop is its lip and its fall.
        assert_eq!(built.tri_count, 3 * 6 + 3 * 2 * 2);
        let origin = key.origin();
        let centre = |q: i32, r: i32| {
            let (x, z) = flat_top_tile_center(q - origin.q, r - origin.r, 1.0);
            Vec2::new(x, z)
        };
        let offset = DROP_OFFSET * 3.0_f32.sqrt();
        let at = |y: f32| -> Vec<Vec2> { built.positions.iter().filter(|p| (p[1] - y).abs() < 1e-4).map(|p| Vec2::new(p[0], p[2])).collect() };
        let (to_water, to_ground) = (height_y(4.0 - 0.5), height_y(2.0));
        for ((q, r), below) in [((1, 0), to_water), ((0, 1), to_ground)] {
            let edge = (centre(0, 0) + centre(q, r)) / 2.0;
            let across = (centre(q, r) - centre(0, 0)).normalize();
            let beyond = at(below).iter().map(|p| (*p - edge).dot(across)).filter(|&d| d > 1e-3 && d <= offset + 1e-4).count();
            assert!(beyond >= 2, "the face to ({q}, {r}) lands beyond its edge, at {below}");
        }
        // The drops from (0, 0) to the lower water and the lower ground, and
        // from (1, 0) to that ground, all meet at the corner the three cells
        // share: each falls straight down the one vertical line at its foot,
        // to its own depth.
        let shared = at(to_water).iter().any(|a| at(to_ground).iter().filter(|b| a.distance(**b) < 1e-4).count() >= 2);
        assert!(shared, "the three drops from one corner hang on one line");
        // A fall says how far down it each vertex stands and how high it
        // is, and the water it lands on how far it came.
        let fallen = height_y(6.0 - 0.5) - to_water;
        let on_fall = |down: f32| built.falls.iter().filter(|f| (f[0] - down).abs() < 1e-6 && (f[1] - fallen).abs() < 1e-4).count();
        assert!(on_fall(1.0) >= 2, "the fall's foot knows its height: {:?}", built.falls);
        assert!(on_fall(0.0) >= 4, "its lip does, and the corners of the water it lands on");
        // Every foot hangs straight under its lip: a vertex over it, at the
        // surface it falls from. The feet on the ground are all drops'; on
        // the lower water, those just beyond the edge it falls over.
        let edge = (centre(0, 0) + centre(1, 0)) / 2.0;
        let across = (centre(1, 0) - centre(0, 0)).normalize();
        let on_water = at(to_water).into_iter().filter(|p| (*p - edge).dot(across) > 1e-3 && (*p - edge).dot(across) <= offset + 1e-4);
        let feet = on_water.map(|p| (p, to_water)).chain(at(to_ground).into_iter().map(|p| (p, to_ground)));
        for (p, y) in feet {
            let over = built.positions.iter().any(|q| q[1] > y + 1e-4 && Vec2::new(q[0], q[2]).distance(p) < 1e-4);
            assert!(over, "a fall stands straight under its lip at {p}");
        }
    }

    /// Water a level apart is in reach: the two cells meet at the corners
    /// they share, between their surfaces, and no face stands between
    /// them, so a river slopes from one level to the next.
    #[test]
    fn water_slopes_between_levels_in_reach() {
        let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
        let water = |q: i32, r: i32| match (q, r) {
            (0, 0) => Some(Ground::through(4.3).into()),
            (1, 0) => Some(Ground::through(3.6).into()),
            _ => None,
        };
        let built = build_water_mesh_region(0, key, &water, &|_, _| Some(Ground::level(9)));
        assert_eq!(built.tri_count, 2 * 6, "two fans and no face between them");
        assert!(built.courses.iter().all(|c| *c == [0.0, 0.0]), "water told no course runs nowhere");
        let east = |q: i32, r: i32| water(q, r).map(|w: common::grid::Water| common::grid::Water::running(w.surface, (1.0, 0.0)));
        let run = build_water_mesh_region(0, key, &east, &|_, _| Some(Ground::level(9)));
        assert!(run.courses.iter().all(|c| (c[0] - 1.0).abs() < 1e-3 && c[1].abs() < 1e-3), "every vertex runs its river's way: {:?}", run.courses);
        let origin = key.origin();
        let centre = |q: i32, r: i32| {
            let (x, z) = flat_top_tile_center(q - origin.q, r - origin.r, 1.0);
            Vec2::new(x, z)
        };
        let edge = (centre(0, 0) + centre(1, 0)) / 2.0;
        let shared: Vec<f32> = built.positions.iter().filter(|p| (Vec2::new(p[0], p[2]) - edge).length() < 0.6).map(|p| p[1]).collect();
        assert_eq!(shared.len(), 4, "each cell's two corners on the edge");
        let (high, low) = (height_y(4.3 - 0.5), height_y(3.6 - 0.5));
        for y in &shared {
            assert!(*y < high - 1e-3 && *y > low + 1e-3, "a shared corner at {y} lies between {low} and {high}");
            assert!((y - shared[0]).abs() < 1e-3, "the cells meet: {shared:?}");
        }
    }

    /// A drop to lower dry ground reaches that ground as it is drawn at
    /// each corner of the edge: where the corner rule meets it with a lower
    /// tile still, lower than the tile itself, the drop goes down to there.
    #[test]
    fn a_drop_reaches_the_ground_as_it_is_drawn() {
        let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
        let [beyond, third] = CORNER_NEIGHBOURS[0];
        let water = |q: i32, r: i32| ((q, r) == (0, 0)).then_some(common::grid::Water::from(28));
        let ground = move |q: i32, r: i32| {
            Some(Ground::level(match (q, r) {
                (0, 0) => 27,
                at if at == beyond => 27,
                at if at == third => 26,
                _ => 30,
            }))
        };
        // Beyond edge 0, the tile at 27 is drawn at corner 0, where it meets
        // the wet tile's ground at 27 and the third tile at 26, lower than
        // itself.
        let drawn = own_corner_z([27, 27, 26].map(|z| Some(Ground::level(z))), 1).expect("all three");
        assert!(drawn < 27.0, "the corner rule draws it lower there: {drawn}");
        let built = build_water_mesh_region(0, key, &water, &ground);
        let reaches = built.positions.iter().any(|p| (p[1] - height_y(drawn)).abs() < 1e-4);
        assert!(reaches, "the drop reaches the ground as it is drawn at that corner, {}", height_y(drawn));
    }

    /// A region millions of tiles out is built as the same region at the
    /// world's origin, its vertices, normals and morph targets bit for bit:
    /// every vector is a tile difference from the region's origin tile.
    #[test]
    fn a_region_builds_the_same_however_far_out() {
        let field = |q: i32, r: i32| Some(Ground::level(((q * 7 + r * 3).rem_euclid(11)) - 5));
        let coarse = |q: i32, r: i32| Some(Ground::level((q * 5 + r * 2).rem_euclid(9)));
        let far = MeshRegionKey { r: 1, mn: 30_000, mm: -60_000 };
        let shift = mesh_region_lattice().cell_center((far.mn, far.mm));
        assert_eq!((shift.0 % 3, shift.1 % 3), (0, 0), "the far region's origin is a coarser centre too");
        let coarse_shift = (shift.0 / 3, shift.1 / 3);
        let far_field = move |q: i32, r: i32| field(q - shift.0, r - shift.1);
        let far_coarse = move |q: i32, r: i32| coarse(q - coarse_shift.0, r - coarse_shift.1);
        let near = build_summary_mesh_region(1, REGION, &field, Some(&coarse), None, None).unwrap();
        let out = build_summary_mesh_region(1, far, &far_field, Some(&far_coarse), None, None).unwrap();
        assert!(far.origin().r.abs() > 1_000_000, "{:?}", far.origin());
        assert_eq!(near.positions, out.positions);
        assert_eq!(near.normals, out.normals);
        assert_eq!(near.coarse, out.coarse);
        assert_eq!(near.indices, out.indices);
    }

    /// A level above the tiles is two triangles to a cell, flat where its
    /// ground is, and a curtain round its rim.
    #[test]
    fn a_level_is_two_triangles_a_cell() {
        let result = build_summary_mesh_region(1, REGION, &|_, _| Some(Ground::level(5)), None, None, None).unwrap();
        let up = |i: &u32| result.normals[*i as usize][1] > 0.5;
        let ground = result.indices.chunks(3).filter(|t| t.iter().all(up)).count() as u32;
        assert_eq!(ground, MESH_REGION_CELLS * 2);
        assert!(result.tri_count > ground, "no curtain hangs from the rim");
        let fans = fan_vertices(REGION, &result);
        let y = fans[0].0.y;
        assert!(fans.iter().all(|(p, _)| (p.y - y).abs() < 1e-5), "flat ground is not flat");
        assert!(fans.iter().all(|(_, n)| (n.y - 1.0).abs() < 1e-5), "flat ground normals are not up");
    }

    /// The tiles are a fan each and a curtain under each edge of the
    /// region's perimeter, 6(2R+1) of them.
    #[test]
    fn flat_tiles_are_fans_plus_perimeter_curtains() {
        let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
        let result = build_summary_mesh_region(0, key, &|_, _| Some(Ground::level(5)), None, None, None).unwrap();
        assert_eq!(result.tri_count, MESH_REGION_CELLS * 6 + 6 * (2 * 9 + 1) * 2);
        // A centre to each tile and 6(R+1)² corners, each a single vertex.
        assert_eq!(fan_vertices(key, &result).len(), MESH_REGION_CELLS as usize + 6 * 10 * 10);
    }

    /// A level's vertices stand one to a cell centre: no two in one place.
    #[test]
    fn a_cell_centre_is_a_single_vertex() {
        let field = |q: i32, r: i32| Some(Ground::level((q * 7 + r * 3).rem_euclid(3)));
        let result = build_summary_mesh_region(1, REGION, &field, None, None, None).unwrap();
        let fans = fan_vertices(REGION, &result);
        let places: HashSet<(i32, i32)> = fans.iter().map(|(p, _)| ((p.x * 16.0).round() as i32, (p.z * 16.0).round() as i32)).collect();
        assert_eq!(places.len(), fans.len());
        assert!(fans.len() >= MESH_REGION_CELLS as usize);
    }

    #[test]
    fn build_waits_for_every_cell_of_region_and_ring() {
        let region_lat = mesh_region_lattice();
        let hole = |q: i32, r: i32| ((q, r) != (0, 0)).then_some(Ground::level(5));
        assert!(build_summary_mesh_region(1, REGION, &hole, None, None, None).is_none(), "built with a cell missing");
        let no_ring = |q: i32, r: i32| (region_lat.cell_id(q, r) == (0, 0)).then_some(Ground::level(5));
        assert!(build_summary_mesh_region(1, REGION, &no_ring, None, None, None).is_none(), "built with the ring missing");
    }

    #[test]
    fn build_waits_for_the_coarser_cells_under_it() {
        let flat = |_: i32, _: i32| Some(Ground::level(5));
        // The coarser cell under the region's centre is absent.
        let hole = |q: i32, r: i32| ((q, r) != (0, 0)).then_some(Ground::level(5));
        assert!(build_summary_mesh_region(1, REGION, &flat, Some(&hole), None, None).is_none(), "built with a coarser cell missing");
        // A ring cell of the coarser cell at the region's edge is absent: the
        // region's cells reach 9 fine cells out, three coarse cells, whose
        // ring is the fourth.
        let far = |q: i32, _: i32| (q != 4).then_some(Ground::level(5));
        assert!(build_summary_mesh_region(1, REGION, &flat, Some(&far), None, None).is_none(), "built with a coarser ring cell missing");
    }

    /// Morphed all the way, a region of tiles is closed: every edge of its
    /// triangles inside it is another triangle's too, each wall having
    /// closed on the one coarser height under its top and its foot.
    #[test]
    fn a_morphed_region_is_closed() {
        let steps = |q: i32, r: i32, n: i32| Some(Ground::level(((q * 7 + r * 13).rem_euclid(5)) * n));
        let fine = |q: i32, r: i32| steps(q, r, 3);
        let coarse = |q: i32, r: i32| steps(q, r, 11);
        let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
        let result = build_summary_mesh_region(0, key, &fine, Some(&coarse), None, None).unwrap();
        let wall = |i: usize| result.normals[i][1].abs() < 1e-3;
        assert!((0..result.positions.len()).any(wall), "the tiles stand no wall");
        let at = |i: u32| {
            let (p, c) = (result.positions[i as usize], result.coarse[i as usize]);
            [(p[0] * 256.0).round() as i64, (c[3] * 256.0).round() as i64, (p[2] * 256.0).round() as i64]
        };
        let mut edges: HashMap<([i64; 3], [i64; 3]), u32> = HashMap::new();
        for tri in result.indices.chunks(3) {
            let [a, b, c] = [at(tri[0]), at(tri[1]), at(tri[2])];
            if a == b || b == c || a == c {
                continue;
            }
            for (u, v) in [(a, b), (b, c), (c, a)] {
                *edges.entry(if u < v { (u, v) } else { (v, u) }).or_default() += 1;
            }
        }
        // Well inside the region's perimeter, where no curtain hangs.
        let inside = |p: &[i64; 3]| ((p[0] * p[0] + p[2] * p[2]) as f64).sqrt() / 256.0 < 0.5 * crate::summary::mesh_region_extent_wu(0) as f64 * 0.6;
        assert!(!edges.keys().any(|(u, v)| inside(u) && inside(v) && u[0] == v[0] && u[2] == v[2] && u[1] != v[1]), "a wall stands morphed");
        let open: Vec<_> = edges.iter().filter(|((u, v), &n)| n == 1 && inside(u) && inside(v)).collect();
        assert!(open.is_empty(), "{} open edges, the first {:?}", open.len(), open.first());
    }

    /// Without a coarser level a vertex's target is itself: the morph is a
    /// no-op and the coarsest level never moves.
    #[test]
    fn coarse_target_is_the_vertex_itself_at_the_coarsest_level() {
        let field = |q: i32, r: i32| Some(Ground::level(((q * 7 + r * 3).rem_euclid(11)) - 5));
        let result = build_summary_mesh_region(1, REGION, &field, None, None, None).unwrap();
        for ((p, n), c) in result.positions.iter().zip(&result.normals).zip(&result.coarse) {
            assert!((c[3] - p[1]).abs() < 1e-5, "target height {} is not the vertex's {}", c[3], p[1]);
            assert!((Vec3::from_array(*n) - Vec3::new(c[0], c[1], c[2])).length() < 1e-5);
        }
    }

    /// Over flat coarser ground every target is that ground, in this
    /// level's frame, whatever the fine relief; and where the coarser field
    /// varies, a fine vertex at a coarser cell's centre — every coarser
    /// centre is one, since levels nest — targets exactly that cell's height.
    #[test]
    fn coarse_targets_lie_on_the_coarser_surface() {
        let fine = |q: i32, r: i32| Some(Ground::level(((q * 7 + r * 3).rem_euclid(11)) - 5));
        let flat = |_: i32, _: i32| Some(Ground::level(20));
        let result = build_summary_mesh_region(1, REGION, &fine, Some(&flat), None, None).unwrap();
        let want = height_y(20.0) - level_depth_bias(1);
        // Fan vertices only: a curtain keeps its own normal and hangs from
        // its corners' targets.
        for (c, _) in result.coarse.iter().zip(&result.normals).filter(|(_, n)| n[1].abs() > 1e-3) {
            assert!((c[3] - want).abs() < 1e-4, "target {} off flat coarser ground at {want}", c[3]);
            assert!((c[1] - 1.0).abs() < 1e-5, "flat coarser ground has a leaning normal");
        }
        assert!(result.positions.iter().any(|p| (p[1] - want).abs() > 0.5), "the fine relief is flat");

        let coarse = |q: i32, r: i32| Some(Ground::level((q * 5 + r * 2).rem_euclid(9)));
        let result = build_summary_mesh_region(1, REGION, &fine, Some(&coarse), None, None).unwrap();
        let coarse_lat = summary_lattice(4);
        let mut centres = 0;
        for ((p, c), _) in result.positions.iter().zip(&result.coarse).zip(&result.normals).filter(|(_, n)| n[1].abs() > 1e-3) {
            let w = Vec3::from_array(*p) + origin_of(REGION);
            let cell = coarse_lat.cell_at(w.xz());
            let (cq, cr) = coarse_lat.cell_center(cell);
            let (cx, cz) = flat_top_tile_center(cq, cr, 1.0);
            if (w.x - cx).abs() > 1e-3 || (w.z - cz).abs() > 1e-3 {
                continue;
            }
            centres += 1;
            let want = height_y(coarse(cell.0, cell.1).unwrap().above(0)) - level_depth_bias(1);
            assert!((c[3] - want).abs() < 1e-4, "target {} at coarser centre {cell:?} (want {want})", c[3]);
        }
        assert!(centres > 0, "no fine vertex sits on a coarser centre");
    }

    #[test]
    fn adjacent_regions_agree_on_shared_vertices() {
        // A varying field whose cells all reach each other, so every corner
        // is met: every vertex the two regions both place must be at the
        // same height, or the seam between them opens.
        let field = |q: i32, r: i32| Some(Ground::level((q * 7 + r * 3).rem_euclid(3)));
        let a = build_summary_mesh_region(1, REGION, &field, None, None, None).unwrap();
        let b = build_summary_mesh_region(1, MeshRegionKey { r: 1, mn: 1, mm: 0 }, &field, None, None, None).unwrap();
        let av = fan_vertices(REGION, &a);
        let mut shared = 0;
        for (pb, _) in fan_vertices(MeshRegionKey { r: 1, mn: 1, mm: 0 }, &b) {
            for (pa, _) in &av {
                if (pa.x - pb.x).abs() < 1e-3 && (pa.z - pb.z).abs() < 1e-3 {
                    shared += 1;
                    assert!((pa.y - pb.y).abs() < 1e-3, "seam opens at {pa:?} vs {pb:?}");
                }
            }
        }
        assert!(shared > 0, "adjacent regions share no vertices");
    }

    /// A cliff: half the field 20 steps higher, far out of reach. The
    /// tiles keep each side's own corners and hang a wall between them; a
    /// level above them stands no face, the cliff a slope between two
    /// rows of its vertices.
    #[test]
    fn a_cliff_is_a_wall_at_the_tiles_and_a_slope_above_them() {
        let field = |q: i32, _r: i32| Some(Ground::level(if q > 0 { 20 } else { 0 }));
        for radius in [0, 1] {
            let result = build_summary_mesh_region(radius, MeshRegionKey { r: radius, mn: 0, mm: 0 }, &field, None, None, None).unwrap();
            let bias = level_depth_bias(radius);
            let (top, foot) = (height_y(20.0) - bias, height_y(0.0) - bias);
            // Away from the region's rim, where curtains hang.
            let inside = |p: &[f32; 3]| p[0].hypot(p[2]) < 0.3 * crate::summary::mesh_region_extent_wu(radius);
            let wall = |y: f32| result.positions.iter().zip(&result.normals).any(|(p, n)| inside(p) && n[1].abs() < 1e-3 && (p[1] - y).abs() < 1e-3);
            let between = result.positions.iter().zip(&result.normals).filter(|(p, n)| n[1].abs() > 1e-3 && p[1] > foot + 0.5 && p[1] < top - 0.5).count();
            if radius == 0 {
                assert!(wall(top) && wall(foot), "no wall spans the cliff from {top} to {foot}");
                assert_eq!(between, 0, "a fan vertex stands partway down the cliff");
            } else {
                assert!(!wall(top) && !wall(foot), "a level above the tiles stands a face");
            }
        }
    }

    /// A level built with its water says at each vertex how far under it
    /// the ground stands: a summary standing under its water by the
    /// painted depth; the dry bank beside it over by its height above
    /// that surface, so the ground crosses the water's level between the
    /// two; a summary water crosses under by the same depth, beside that
    /// water or not, its stream its own; dry ground with none beside it
    /// to tell a level, under; and a level built without says nothing.
    #[test]
    fn a_level_says_how_far_under_water_its_ground_stands() {
        let ground = |q: i32, r: i32| Some(Ground::level(if (q, r) == (0, 0) { 4 } else { 9 }));
        let wet = |q: i32, r: i32| {
            Some(match (q, r) {
                (0, 0) => Painted::Under,
                (-1, 0) | (5, 0) => Painted::Crossed,
                _ => Painted::Dry,
            })
        };
        assert!(build_summary_mesh_region(1, REGION, &ground, None, None, None).unwrap().under.is_empty());
        let built = build_summary_mesh_region(1, REGION, &ground, None, None, Some(&wet)).unwrap();
        assert_eq!(built.under.len(), built.positions.len());
        let at = |x: f32, z: f32| {
            let found = built.positions.iter().zip(&built.normals).position(|(p, n)| n[1] > 0.5 && (p[0] - x).abs() < 1e-3 && (p[2] - z).abs() < 1e-3);
            built.under[found.expect("a vertex there")][0]
        };
        assert!((at(0.0, 0.0) - PAINTED_DEPTH).abs() < 1e-4, "the wet summary");
        let (x, z) = flat_top_tile_center(3, 0, 1.0);
        let bank = PAINTED_DEPTH - (height_y(9.0) - height_y(4.0));
        assert!((at(x, z) - bank).abs() < 1e-3 && bank < 0.0, "the bank beside it: {} for {bank}", at(x, z));
        let (x, z) = flat_top_tile_center(-3, 0, 1.0);
        assert!((at(x, z) - PAINTED_DEPTH).abs() < 1e-4, "a stream above the water beside it");
        let (x, z) = flat_top_tile_center(15, 0, 1.0);
        assert!((at(x, z) - PAINTED_DEPTH).abs() < 1e-4, "a stream with no level beside it");
        let (x, z) = flat_top_tile_center(9, 0, 1.0);
        assert!((at(x, z) - PAINTED_DEPTH).abs() < 1e-4, "dry ground with no level beside it");
    }

    /// A region's layer puts every part of its cells and ring on a texel of
    /// its own, the centre cell's centre part at the middle and its corner
    /// part a finer step up both axes, a wet part with its canopy and the
    /// wet bit but on the last level, and waits for a cell that is not there.
    #[test]
    fn a_parts_layer_puts_each_part_on_its_own_texel() {
        use common::cover::{Canopy, Content, Cover};
        for radius in [1, 4] {
            let key = MeshRegionKey { r: radius, mn: 1, mm: -1 };
            let centre = mesh_region_lattice().cell_center((key.mn, key.mm));
            let wood = Canopy::of(Cover::NONE.with(0, Content::Pine));
            let brush = Canopy::of(Cover::NONE.with(0, Content::Brush));
            let canopy = |q: i32, r: i32| {
                let mut cell = SummaryCell { canopy: [wood; PARTS], ..Default::default() };
                if (q, r) == centre {
                    cell.canopy[7] = brush;
                    cell.wet = 1 << 1;
                }
                Some(cell)
            };
            let layer = parts_layer(radius, key, &canopy).expect("every cell is there");
            let reach = crate::summary::MESH_REGION_RADIUS + 1;
            let cells = 3 * reach * reach + 3 * reach + 1;
            assert_eq!(layer.iter().filter(|&&t| t != 0).count(), cells as usize * PARTS, "r={radius}");
            let at = |column: i32, row: i32| layer[(row * PARTS_LAYER_SIDE as i32 + column) as usize];
            assert_eq!(at(PARTS_LAYER_HALF, PARTS_LAYER_HALF), wood.bits());
            assert_eq!(at(PARTS_LAYER_HALF + 1, PARTS_LAYER_HALF + 1), brush.bits());
            assert_eq!(at(PARTS_LAYER_HALF + 1, PARTS_LAYER_HALF), wood.bits() | PART_WET, "part 1 is one finer step along q");
            let hole = |q: i32, r: i32| if (q, r) == (centre.0 + 10, centre.1) { None } else { canopy(q, r) };
            assert!(parts_layer(radius, key, &hole).is_none(), "a ring cell that is not there");
        }
        let last = *crate::summary::LOD_LEVELS.last().expect("a ladder");
        let key = MeshRegionKey { r: last, mn: 0, mm: 0 };
        let wet = |_: i32, _: i32| Some(SummaryCell { wet: (1u16 << PARTS) - 1, ..Default::default() });
        let layer = parts_layer(last, key, &wet).expect("every cell is there");
        assert!(layer.iter().all(|&t| t & PART_WET == 0), "the last level is dry");
    }

    /// A level built with a canopy carries one per vertex, its cell's own,
    /// none under a curtain, and none at all when built without.
    #[test]
    fn canopy_rides_each_cells_own_vertex() {
        use common::cover::{Canopy, Content, Cover};
        let flat = |_: i32, _: i32| Some(Ground::level(5));
        let bare = build_summary_mesh_region(1, REGION, &flat, None, None, None).unwrap();
        assert!(bare.canopy.is_empty());

        let pines = [Canopy::of(Cover::NONE.with(0, Content::Pine).with(1, Content::Pine)); PARTS];
        let one = |q: i32, r: i32| Some(if (q, r) == (0, 0) { pines } else { [Canopy::NONE; PARTS] });
        let result = build_summary_mesh_region(1, REGION, &flat, None, Some(&one), None).unwrap();
        assert_eq!(result.canopy.len(), result.positions.len());
        let own = canopy_vertex(&pines);
        assert!((own[0] - 2.0 / 3.0).abs() < 1e-6 && own[1] == own[0] && own[2] == 0.0, "density, all of it pine");
        let at_centre = result.positions.iter().zip(&result.canopy).find(|(p, _)| p[0].abs() < 1e-4 && p[2].abs() < 1e-4);
        let (_, centre) = at_centre.expect("the origin cell's centre vertex");
        assert_eq!(*centre, own);
        let none = result.canopy.iter().filter(|c| **c == [0.0; 4]).count();
        assert_eq!(none, result.canopy.len() - 1, "everything else, curtains included, carries nothing");
    }
}
