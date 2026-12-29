//! The tiles' mesh, a region at a time, on the terrain surface.
//!
//! A region is a radius-9 hex ball of tiles (271), one mesh: every tile is
//! a fan from its centre to six corners shared with its neighbours
//! (`crate::surface`), with a wall where the corner rule leaves one.
//! Adjacent regions place the vertices they share from the same heights
//! and meet without seams. The ground past the tiles is the islands' own
//! meshes (`crate::relief`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use bevy::math::{Vec2, Vec3, Vec3Swizzles};
use common::corner::{Bends, CORNER_NEIGHBOURS};
use common::grid::{Floor, Ground};
use crate::{
    chunk::{self, ChunkId},
    geometry::{flat_top_tile_center, hex_ball_tiles},
    outline::{corners, Outline},
    summary::{SummaryLattice, canonical_vertex_id, level_depth_bias, mesh_region_lattice, summary_lattice},
    surface::{
        banded, centre_normal, fan_weights, own_corner_normal, own_corner_z, shut_at, Band, Rock,
        height_y, tile_walks,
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
#[derive(Default)]
pub struct SummaryMeshResult {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Per vertex of the ground, how far the rock over it shuts out the
    /// sky: none in the open to whole under a roof. Empty for tiles built
    /// with nothing hollow.
    pub shut: Vec<f32>,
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
    /// run between them. On a fall's face, how far the vertex is from each
    /// side of its sheet instead, in world units, told no further than past
    /// the face beside it: a sheet parts where its lip turns outward, round
    /// a tile's corner, and ends where the water beside it falls no further,
    /// and is one across a corner its lip turns in at. Empty for ground.
    pub courses: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// The triangles of a water mesh that are its falls' faces, apart from
    /// `indices`, over the same vertices: a fall is drawn whole, where the
    /// water lying level is seen through. Empty for ground.
    pub fall_indices: Vec<u32>,
    pub tri_count: u32,
}

impl SummaryMeshResult {
    /// What a ground mesh carries in its texture coordinates' place, a vertex at a
    /// time: which `biome` it is in, by its place in the mesh, then how far rock shuts the sky out of it ([`SummaryMeshResult::shut`]), nought where
    /// nothing is hollow.
    pub fn ground_uv(&self, biome: impl Fn(Vec2) -> common::Biome) -> Vec<[f32; 2]> {
        self.positions.iter().enumerate().map(|(i, &[x, _, z])| [biome(Vec2::new(x, z)) as usize as f32, self.shut.get(i).copied().unwrap_or(0.0)]).collect()
    }
}

/// Cells in a mesh region: the hex ball of `MESH_REGION_RADIUS`.
pub const MESH_REGION_CELLS: u32 = hex_ball_tiles(crate::summary::MESH_REGION_RADIUS);

/// A tile's fan as it is drawn: its outline in XZ from the centre of the
/// frame's tile, centre and corner heights in world Y before the level's
/// depth bias, and the vertex normals. Corners are the cell's own by
/// [`own_corner_z`].
pub struct Fan {
    pub outline: Outline,
    pub centre_y: f32,
    pub corner_y: [f32; 6],
    pub centre_n: Vec3,
    pub corner_n: [Vec3; 6],
}

/// The fan of `cell` on `lattice`, its corners off the hexagon's by
/// `bends`, from a height lookup over the lattice, in the frame of tile
/// `frame`: every centre is taken as a tile difference from
/// it before it becomes a vector, so the fan is exact however far out it
/// is. None while the cell or one of its six neighbours is absent: a
/// corner with a cell missing would not be the corner the neighbour draws.
pub fn cell_fan(
    lattice: &SummaryLattice,
    cell: (i32, i32),
    bends: Bends,
    frame: qrz::Qrz,
    height: impl Fn(i32, i32) -> Option<Ground>,
) -> Option<Fan> {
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
    let outline = Outline::new(centre, bends);
    let outline = Outline { corners: outline.corners.map(|corner| corner * lattice.scale as f32), ..outline };
    let centre_y = height_y(z.above(0));
    let mut corner_y = [0.0; 6];
    let mut corner_n = [Vec3::Y; 6];
    let mut corner_pos = [Vec3::ZERO; 6];
    for i in 0..6 {
        let [a, b] = CORNER_NEIGHBOURS[i];
        let na = (cell.0 + a.0, cell.1 + a.1);
        let nb = (cell.0 + b.0, cell.1 + b.1);
        let tiles = [Some(z), Some(height(na.0, na.1)?), Some(height(nb.0, nb.1)?)];
        let walks = tile_walks(tiles);
        let cz = own_corner_z(tiles, walks)?;
        corner_y[i] = height_y(cz);
        corner_pos[i] = (centre + outline.corners[i]).extend(corner_y[i]).xzy();
        corner_n[i] = own_corner_normal([centre_3d(cell)?, centre_3d(na)?, centre_3d(nb)?], walks, corner_y[i]);
    }
    let centre_n = centre_normal(Vec3::new(centre.x, centre_y, centre.y), corner_pos);
    Some(Fan { outline, centre_y, corner_y, centre_n, corner_n })
}

/// The drawn surface from a height lookup over its lattice and where its
/// cells' corners stand, made as it is read: what stands on the ground stands on it. It is its cells' fans,
/// read in the frame of a tile, as a region's own vertices are.
pub struct LevelSurface<'a> {
    lattice: SummaryLattice,
    frame: qrz::Qrz,
    height: &'a dyn Fn(i32, i32) -> Option<Ground>,
    bends: &'a dyn Fn(i32, i32) -> Bends,
    fans: HashMap<(i32, i32), Option<Fan>>,
}

impl<'a> LevelSurface<'a> {
    pub fn new(radius: u32, frame: qrz::Qrz, height: &'a dyn Fn(i32, i32) -> Option<Ground>, bends: &'a dyn Fn(i32, i32) -> Bends) -> Self {
        LevelSurface { lattice: summary_lattice(radius), frame, height, bends, fans: HashMap::new() }
    }

    /// Height (world Y, before any bias) and normal at `xz` from the
    /// centre of the frame's tile. None while a cell the surface there
    /// reads is absent. On a face between two cells it reads the cell the
    /// point falls to.
    pub fn at(&mut self, xz: Vec2) -> Option<(f32, Vec3)> {
        let mut cell = self.lattice.cell_from((self.frame.q, self.frame.r), xz);
        // Past a side bent in, the point is the next cell's.
        for _ in 0..2 {
            let Some((dq, dr)) = self.fan(cell)?.outline.beyond(xz) else { break };
            cell = (cell.0 + dq, cell.1 + dr);
        }
        self.on(cell, xz)
    }

    /// The height and the normal of the surface of `cell` at `xz`, run on
    /// past its sides where `xz` lies out over one: what stands on a tile
    /// stands on that tile, though a cliff bends in under it.
    pub fn on(&mut self, cell: (i32, i32), xz: Vec2) -> Option<(f32, Vec3)> {
        let fan = self.fan(cell)?;
        let ((i, j), w) = fan_weights(xz, &fan.outline);
        let y = w.x * fan.centre_y + w.y * fan.corner_y[i] + w.z * fan.corner_y[j];
        let n = w.x * fan.centre_n + w.y * fan.corner_n[i] + w.z * fan.corner_n[j];
        Some((y, n.normalize_or(Vec3::Y)))
    }

    fn fan(&mut self, cell: (i32, i32)) -> Option<&Fan> {
        let (lattice, frame, height, bends) = (&self.lattice, self.frame, self.height, self.bends);
        self.fans.entry(cell).or_insert_with(|| cell_fan(lattice, cell, bends(cell.0, cell.1), frame, height)).as_ref()
    }
}

/// Build a mesh region at `radius` from a height lookup over its
/// lattice: `height(sq, sr)` is the cell's ground, or None while its data
/// is absent. At r = 0 the lattice coordinates are tile coordinates.
///
/// A fan to a cell, its corners met by the corner rule, and a face down
/// each edge the rule leaves standing.
///
/// `hollow` gives the tiles under a column's ground, highest first, and
/// `bends` where a cell's corners stand off its hexagon's, for every tile
/// of a column alike.
///
/// Built only once every cell of the region and of the ring around it has
/// a height, the ring being what the perimeter corners are made of, and
/// then final: heights are durable. Returns None until then.
pub fn build_summary_mesh_region(
    radius: u32,
    region_key: MeshRegionKey,
    height: &dyn Fn(i32, i32) -> Option<Ground>,
    bends: &dyn Fn(i32, i32) -> Bends,
    hollow: Option<&dyn Fn(i32, i32) -> Vec<Floor>>,
) -> Option<SummaryMeshResult> {
    let lattice = summary_lattice(radius);
    let region_lat = mesh_region_lattice();
    let region_id = (region_key.mn, region_key.mm);

    let origin = region_key.origin();

    // Heights for the region and its ring — the ring only feeds corners.
    let region_cells: Vec<(i32, i32)> = region_lat.tiles_in_cell(region_id).collect();
    let mut heights: HashMap<(i32, i32), Ground> = HashMap::new();
    // What is hollow under each of those columns, where anything is.
    let mut hollows: HashMap<(i32, i32), Vec<Floor>> = HashMap::new();
    for &(sq, sr) in &region_cells {
        for (dq, dr) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)] {
            let cell = (sq + dq, sr + dr);
            if heights.contains_key(&cell) {
                continue;
            }
            heights.insert(cell, height(cell.0, cell.1)?);
            if let Some(under) = hollow.map(|hollow| hollow(cell.0, cell.1)).filter(|under| !under.is_empty()) {
                hollows.insert(cell, under);
            }
        }
    }

    let ground = |q: i32, r: i32| heights.get(&(q, r)).copied();
    let under = |q: i32, r: i32| hollows.get(&(q, r)).map_or(&[][..], Vec::as_slice);
    let mut tiles = Tiles::new(lattice, origin, level_depth_bias(radius), &ground, &under, bends);
    for &cell in &region_cells {
        tiles.open(cell, Parts::ALL)?;
    }
    for &cell in &region_cells {
        for nth in 0..under(cell.0, cell.1).len() {
            tiles.under(cell, nth, Parts::ALL)?;
        }
    }
    let built = tiles.built;
    let indices = [built.indices, built.faces].concat();
    Some(SummaryMeshResult {
        tri_count: indices.len() as u32 / 3,
        positions: built.positions,
        normals: built.normals,
        shut: if hollow.is_some() { built.shut } else { Vec::new() },
        falls: Vec::new(),
        courses: Vec::new(),
        indices,
        fall_indices: Vec::new(),
    })
}

/// What of a tile is drawn: its own ground, the rock over it, the faces down
/// from its ground to what is lower beside it, and which of its sides, counted
/// round it, those and the rock beside what is hollow are drawn toward.
#[derive(Clone, Copy)]
pub(crate) struct Parts {
    pub ground: bool,
    pub roof: bool,
    pub faces: bool,
    pub toward: [bool; 6],
}

impl Parts {
    const ALL: Parts = Parts { ground: true, roof: true, faces: true, toward: [true; 6] };
}

/// Tiles drawn each as itself: a fan to a tile, its corners met by the
/// corner rule, and a face down each edge the rule leaves standing; and
/// under the open ground, what is hollow as the faces of the rock about it.
/// The tiles' own mesh is made of it, and the far ground where that hands
/// over to it (`crate::relief`), so the two are one surface.
pub(crate) struct Tiles<'a> {
    lattice: SummaryLattice,
    frame: qrz::Qrz,
    bias: f32,
    ground: &'a dyn Fn(i32, i32) -> Option<Ground>,
    hollow: &'a dyn Fn(i32, i32) -> &'a [Floor],
    bends: &'a dyn Fn(i32, i32) -> Bends,
    /// The rock at a corner, where another says how it lies.
    pub rock: Option<&'a dyn Fn((i32, i32), usize) -> Rc<Rock>>,
    rocks: RefCell<HashMap<(i32, i32), Rc<Rock>>>,
    /// A corner vertex is shared by the cells that hold the same height
    /// there: all of them, but where the corner rule leaves the tiles a wall.
    corners: HashMap<((i32, i32), i64), u32>,
    pub built: TileMesh,
}

impl<'a> Tiles<'a> {
    /// Tiles of `lattice` drawn in the frame of tile `frame`, `bias` under
    /// where they stand: `ground` gives a cell's open ground, `hollow` the
    /// tiles under it, highest first, and `bends` where its corners stand
    /// off its hexagon's.
    pub fn new(
        lattice: SummaryLattice,
        frame: qrz::Qrz,
        bias: f32,
        ground: &'a dyn Fn(i32, i32) -> Option<Ground>,
        hollow: &'a dyn Fn(i32, i32) -> &'a [Floor],
        bends: &'a dyn Fn(i32, i32) -> Bends,
    ) -> Self {
        Tiles { lattice, frame, bias, ground, hollow, bends, rock: None, rocks: RefCell::default(), corners: HashMap::new(), built: TileMesh::default() }
    }

    /// The tile in a column that one with its feet on the level `feet`
    /// beside it meets, and where the rock over that begins: the column's
    /// own ground, or what is hollow under it where that opens at that
    /// height.
    fn met(&self, (q, r): (i32, i32), feet: i32) -> Option<(Ground, Option<Ground>)> {
        let top = (self.ground)(q, r)?;
        Some(stood_under(top, (self.hollow)(q, r), feet).map_or((top, None), |floor| (floor.ground, Some(floor.roof))))
    }

    /// The rock over a tile of `cell` standing at the level `z`, beginning
    /// at `roof`, at the corner it shares with two others: met by the
    /// corner rule with the rock over the tiles one standing there meets in
    /// them, as ground is with ground. What hangs from it, the front of a
    /// roof and the rock beside a hollow, ends on it.
    fn lid_at(&self, cell: (i32, i32), z: i32, roof: Ground, others: [(i32, i32); 2]) -> f32 {
        let beside = |other: (i32, i32)| if other == cell { Some(roof) } else { self.met(other, z).and_then(|(_, lid)| lid) };
        let roofs = [Some(roof), beside(others[0]), beside(others[1])];
        height_y(own_corner_z(roofs, tile_walks(roofs)).unwrap_or(roof.above(0))) - self.bias
    }

    /// Where a face down the edge from corner `i` of `cell` to a tile that
    /// stands at `facing` ends at the highest, of the tiles `below` in its
    /// column: on the rock over the first whose air that tile stands in.
    fn lintel(&self, cell: (i32, i32), below: &[Floor], facing: Ground, i: usize) -> Option<(f32, f32)> {
        let mouth = below.iter().find(|floor| facing.z < floor.roof.z)?;
        let lid = |k: usize| self.lid_at(cell, mouth.ground.z, mouth.roof, about(cell, k));
        Some((lid(i), lid((i + 1) % 6)))
    }

    /// The rock at corner `k` of `cell`: each column about it from under its
    /// lowest tile up to its ground, less the air over what is hollow there.
    fn rock_at(&self, cell: (i32, i32), k: usize) -> Rc<Rock> {
        if let Some(rock) = self.rock {
            return rock(cell, k);
        }
        let gather = || {
            let [a, b] = about(cell, k);
            let columns = [cell, a, b];
            let spans = std::array::from_fn(|n| {
                let (column, others) = (columns[n], [columns[(n + 1) % 3], columns[(n + 2) % 3]]);
                let stands = |own: Ground| {
                    let [a, b] = others.map(|other| self.met(other, own.z).map_or(own, |(ground, _)| ground));
                    height_y(own_at(own, a, b).unwrap_or(own.above(0))) - self.bias
                };
                let mut from = f32::NEG_INFINITY;
                let mut spans = Vec::new();
                for floor in (self.hollow)(column.0, column.1).iter().rev() {
                    spans.push((from, stands(floor.ground)));
                    from = self.lid_at(column, floor.ground.z, floor.roof, others);
                }
                spans.extend((self.ground)(column.0, column.1).map(|top| (from, stands(top))));
                spans
            });
            // The tiles beside one another in turn, as a side of each has
            // the next.
            let faces = std::array::from_fn(|n| {
                let ((q, r), (nq, nr)) = (columns[n], columns[(n + 1) % 3]);
                Outline::new(Vec2::ZERO, (self.bends)(q, r)).toward((nq - q, nr - r)).map(|side| side.out)
            });
            Rc::new(Rock { spans, faces })
        };
        self.rocks.borrow_mut().entry(canonical_vertex_id(cell.0, cell.1, k)).or_insert_with(gather).clone()
    }

    /// The bands of a face down the side from corner `i` of `cell`, from the
    /// heights of its top at its two ends to those of its foot.
    fn bands(&self, cell: (i32, i32), i: usize, top: (f32, f32), foot: (f32, f32)) -> Vec<Band> {
        let ends = [self.rock_at(cell, i), self.rock_at(cell, (i + 1) % 6)];
        banded([(&ends[0], foot.0, top.0), (&ends[1], foot.1, top.1)])
    }

    /// The fan of a tile of `cell` standing at `own`, met with the tiles
    /// one standing there meets in the columns round it, which is how what
    /// is hollow there meets it.
    fn fan_of(&self, cell: (i32, i32), own: Ground) -> Option<Fan> {
        let beside = |q: i32, r: i32| if (q, r) == cell { Some(own) } else { self.met((q, r), own.z).map(|(ground, _)| ground) };
        cell_fan(&self.lattice, cell, (self.bends)(cell.0, cell.1), self.frame, beside)
    }

    /// The face down side `i` of a tile of `cell` standing at `own`, its
    /// corners there at `top`, to the lower tile it meets across it: to its
    /// ground, or to what is hollow under it where this one looks into that,
    /// be it under a ledge it is a jump up to;
    /// and no further than the rock over one of the tiles `below` this one
    /// that the other looks into. Its feet and the way it faces, none where
    /// nothing lower lies there.
    fn face_from(&self, cell: (i32, i32), own: Ground, below: &[Floor], i: usize, top: (Vec3, Vec3)) -> Option<Option<(Vec3, Vec3, Vec3)>> {
        let j = (i + 1) % 6;
        let at = |(dq, dr): (i32, i32)| self.met((cell.0 + dq, cell.1 + dr), own.z).map(|(ground, _)| ground);
        let (Some(facing), Some(zi), Some(zj)) = (at(CORNER_NEIGHBOURS[i][0]), at(CORNER_NEIGHBOURS[i][1]), at(CORNER_NEIGHBOURS[j][0])) else { return Some(None) };
        let hollow = (self.hollow)(cell.0 + CORNER_NEIGHBOURS[i][0].0, cell.1 + CORNER_NEIGHBOURS[i][0].1);
        let facing = hollow.iter().find(|floor| floor.ground.z <= own.z && own.z < floor.roof.z).map_or(facing, |floor| floor.ground);
        let low = (own_at(facing, own, zi)?, own_at(facing, zj, own)?);
        Some(face_down(top, low, self.lintel(cell, below, facing, i), self.bias))
    }

    /// Draws the open ground of `cell`. None while a cell it reads is
    /// absent.
    pub fn open(&mut self, cell: (i32, i32), parts: Parts) -> Option<()> {
        let own = (self.ground)(cell.0, cell.1)?;
        let fan = self.fan_of(cell, own)?;
        let corner = fan_corners(&fan, self.bias);
        if parts.ground {
            let corners = std::array::from_fn(|i| {
                // The cells that meet at a corner each work its height out in
                // their own order, and agree to within a float's last bits.
                let id = (canonical_vertex_id(cell.0, cell.1, i), (fan.corner_y[i] * 256.0).round() as i64);
                *self.corners.entry(id).or_insert_with(|| self.built.vertex(corner[i], fan.corner_n[i], 0.0))
            });
            let centre = self.built.vertex(fan.outline.middle.extend(fan.centre_y - self.bias).xzy(), fan.centre_n, 0.0);
            self.built.fan(centre, corners, false);
        }
        let below = (self.hollow)(cell.0, cell.1);
        for i in (0..6).filter(|&i| parts.faces && parts.toward[i]) {
            let (a, b) = (corner[i], corner[(i + 1) % 6]);
            let Some((low_a, low_b, n)) = self.face_from(cell, own, below, i, (a, b))? else { continue };
            let bands = self.bands(cell, i, (a.y, b.y), (low_a.y, low_b.y));
            self.built.face([(a, 0.0), (b, 0.0), (low_b, 0.0), (low_a, 0.0)], &bands, n, false);
        }
        Some(())
    }

    /// Draws the `nth` tile under the ground of `cell`, highest first, as
    /// the faces of the rock about it: its floor as the ground is drawn, the
    /// rock over it from beneath, and the rock beside it where no tile it
    /// meets in that column leaves the way open. None while a cell it reads
    /// is absent.
    pub fn under(&mut self, cell: (i32, i32), nth: usize, parts: Parts) -> Option<()> {
        let column = (self.hollow)(cell.0, cell.1);
        let Floor { ground, roof, .. } = column[nth];
        // The tile one standing on this floor meets in the column `d` off,
        // and where the rock over that begins.
        let near = |tiles: &Self, d: (i32, i32)| tiles.met((cell.0 + d.0, cell.1 + d.1), ground.z);
        let fan = self.fan_of(cell, ground)?;
        let corner = fan_corners(&fan, self.bias);
        let shut: [f32; 6] = std::array::from_fn(|i| {
            let roofed = |d: (i32, i32)| near(self, d).is_none_or(|(there, lid)| lid.is_some() || there.z >= roof.z);
            shut_at(CORNER_NEIGHBOURS[i].map(roofed))
        });
        let lid: [Vec3; 6] = std::array::from_fn(|i| Vec3::new(corner[i].x, self.lid_at(cell, ground.z, roof, about(cell, i)), corner[i].z));
        if parts.ground {
            let centre = self.built.vertex(fan.outline.middle.extend(fan.centre_y - self.bias).xzy(), fan.centre_n, 1.0);
            let floor = std::array::from_fn(|i| self.built.vertex(corner[i], fan.corner_n[i], shut[i]));
            self.built.fan(centre, floor, false);
        }
        if parts.roof {
            let middle = self.built.vertex(fan.outline.middle.extend(height_y(roof.above(0)) - self.bias).xzy(), Vec3::NEG_Y, 1.0);
            let over = std::array::from_fn(|i| self.built.vertex(lid[i], Vec3::NEG_Y, shut[i]));
            self.built.fan(middle, over, true);
        }

        let deeper = &column[nth + 1..];
        for i in (0..6).filter(|&i| parts.toward[i]) {
            let j = (i + 1) % 6;
            let (a, b) = (corner[i], corner[j]);
            // The face down to a tile that stands lower, as the open
            // ground's is drawn.
            if parts.faces {
                if let Some((low_a, low_b, n)) = self.face_from(cell, ground, deeper, i, (a, b))? {
                    let bands = self.bands(cell, i, (a.y, b.y), (low_a.y, low_b.y));
                    self.built.face([(a, shut[i]), (b, shut[j]), (low_b, shut[j]), (low_a, shut[i])], &bands, n, false);
                }
            }
            // The rock that stands up to this one's roof or past it in the
            // column beside: from the roof of the highest tile there that is
            // under it, or from the floor up where that is lower or there is
            // none. Whatever rock lies lower in this one's air is the face of
            // a tile that stands in it.
            let [(beside, past_a), (_, past_b)] = [(about(cell, i)[0], about(cell, i)[1]), (about(cell, j)[1], about(cell, j)[0])];
            if (self.ground)(beside.0, beside.1)?.z < roof.z {
                continue;
            }
            let (foot_a, foot_b) = match (self.hollow)(beside.0, beside.1).iter().find(|floor| floor.ground.z < roof.z) {
                Some(open) if open.roof.z >= roof.z => continue,
                Some(under) if under.roof.z > ground.z => {
                    let lid = |past| self.lid_at(beside, under.ground.z, under.roof, [cell, past]);
                    (lid(past_a), lid(past_b))
                }
                _ => (a.y, b.y),
            };
            if lid[i].y <= foot_a + 1e-4 && lid[j].y <= foot_b + 1e-4 {
                continue;
            }
            let inward = (a - b).normalize_or_zero().cross(Vec3::NEG_Y).normalize_or_zero();
            let bands = self.bands(cell, i, (lid[i].y, lid[j].y), (foot_a, foot_b));
            self.built.face([(lid[i], shut[i]), (lid[j], shut[j]), (Vec3::new(b.x, foot_b, b.z), shut[j]), (Vec3::new(a.x, foot_a, a.z), shut[i])], &bands, inward, true);
        }
        Some(())
    }
}

/// The two cells that share corner `k` of `cell` with it.
fn about(cell: (i32, i32), k: usize) -> [(i32, i32); 2] {
    CORNER_NEIGHBOURS[k].map(|(dq, dr)| (cell.0 + dq, cell.1 + dr))
}

/// A cell's own height at the corner it shares with two others.
fn own_at(own: Ground, a: Ground, b: Ground) -> Option<f32> {
    let tiles = [Some(own), Some(a), Some(b)];
    own_corner_z(tiles, tile_walks(tiles))
}

/// The tile under the ground `top` of its column that one with its feet on
/// the level `feet` beside the column meets, of those there, `under`; none
/// where that is the ground itself.
pub(crate) fn stood_under(top: Ground, under: &[Floor], feet: i32) -> Option<&Floor> {
    let tiles = std::iter::once((top.z, None)).chain(under.iter().map(|floor| (floor.ground.z, Some(floor.roof.z))));
    let level = common::grid::stood(tiles, feet).filter(|&level| level != top.z)?;
    under.iter().find(|floor| floor.ground.z == level)
}

/// Tiles as a mesh: its vertices, each with the way it faces and how far
/// rock shuts the sky out of it, the triangles of their tops, and those of
/// the faces between them.
#[derive(Default)]
pub(crate) struct TileMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub shut: Vec<f32>,
    pub indices: Vec<u32>,
    pub faces: Vec<u32>,
}

impl TileMesh {
    /// A vertex at `p` facing `n`, the sky shut out of it by `shut`.
    fn vertex(&mut self, p: Vec3, n: Vec3, shut: f32) -> u32 {
        self.positions.push(p.to_array());
        self.normals.push(n.to_array());
        self.shut.push(shut);
        (self.positions.len() - 1) as u32
    }

    /// The six triangles about `centre` through a tile's `corners`,
    /// counted round it: seen from above, or from beneath where `down`.
    fn fan(&mut self, centre: u32, corners: [u32; 6], down: bool) {
        for i in 0..6 {
            let j = (i + 1) % 6;
            self.indices.extend(if down { [centre, corners[i], corners[j]] } else { [centre, corners[j], corners[i]] });
        }
    }

    /// A face, a band at a time, each of four vertices of its own. Its
    /// `corners` are its place and how far the sky is shut out of it at the
    /// two along its top, then the two under them back the other way; it
    /// looks as its bands do, and square to itself, `n`, where they do not
    /// say. `inward` is a face seen from the side its top runs right to
    /// left.
    fn face(&mut self, corners: [(Vec3, f32); 4], bands: &[Band], n: Vec3, inward: bool) {
        let up = |foot: (Vec3, f32), top: (Vec3, f32), share: f32| (foot.0 + (top.0 - foot.0) * share, foot.1 + (top.1 - foot.1) * share);
        for band in bands {
            let looks = band.looks.map(|looks| looks.map_or(n, |way| way.extend(0.0).xzy()));
            let at = [(corners[3], corners[0], band.to, looks[0]), (corners[2], corners[1], band.to, looks[1]), (corners[2], corners[1], band.from, looks[1]), (corners[3], corners[0], band.from, looks[0])].map(|(foot, top, share, looks)| {
                let (place, shut) = up(foot, top, share);
                self.vertex(place, looks, shut)
            });
            self.faces.extend(if inward { [at[0], at[2], at[1], at[0], at[3], at[2]] } else { [at[0], at[1], at[2], at[0], at[2], at[3]] });
        }
    }
}

/// A fan's six corners in the mesh's frame, `bias` under where they are
/// drawn.
fn fan_corners(fan: &Fan, bias: f32) -> [Vec3; 6] {
    std::array::from_fn(|i| (fan.outline.middle + fan.outline.corners[i]).extend(fan.corner_y[i] - bias).xzy())
}

/// The face that hangs from the edge of a tile between the corners at
/// `top`, the first and the second counted round the tile, down to the
/// tile facing it there, whose own heights at those two corners are
/// `low`: its two feet and the way it faces, none where that tile's
/// corners stand no lower. Where the facing tile stands under the rock
/// over a tile below this one, the air over it is the hollow's, and the
/// face stops at the foot of that rock, `lintel` at the two corners.
/// An end the neighbour stands over is the neighbour's to draw, and the
/// face closes on its own corner there.
fn face_down(top: (Vec3, Vec3), low: (f32, f32), lintel: Option<(f32, f32)>, bias: f32) -> Option<(Vec3, Vec3, Vec3)> {
    let lintel = lintel.unwrap_or((f32::MIN, f32::MIN));
    let foot = ((height_y(low.0) - bias).max(lintel.0), (height_y(low.1) - bias).max(lintel.1));
    let over = (top.0.y > foot.0 + 1e-4, top.1.y > foot.1 + 1e-4);
    if !over.0 && !over.1 {
        return None;
    }
    let feet = (if over.0 { Vec3::new(top.0.x, foot.0, top.0.z) } else { top.0 }, if over.1 { Vec3::new(top.1.x, foot.1, top.1.z) } else { top.1 });
    let outward = (top.1 - top.0).normalize_or_zero().cross(Vec3::NEG_Y).normalize_or_zero();
    Some((feet.0, feet.1, if outward.length_squared() > 0.5 { outward } else { Vec3::Z }))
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

/// Build the water of a mesh region at `radius`: a fan over every tile
/// with water, a column's ground and what is hollow under it alike, from
/// its surface at its centre to its corners, each met with the water of
/// the tiles sharing it, those of the columns round it that one afloat on
/// it has to do with, by the corner rule as the ground's are, so a river slopes from one level to the next and stands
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
/// `running(sq, sr)` is the water over a cell's ground, its surface and the
/// way it runs, `ground(sq, sr)` that ground, each None where unknown, and
/// water None where it is dry; `bends(sq, sr)` is where its corners stand
/// off its hexagon's, and `hollow(sq, sr)` the tiles under it, highest
/// first. Every vertex carries the way its water runs
/// ([`SummaryMeshResult::courses`]). Water at zero is not built: the sea is one plane drawn to the
/// horizon. Sinks by the level's depth bias with the ground, and is empty
/// where nothing is flooded.
pub fn build_water_mesh_region(
    radius: u32,
    region_key: MeshRegionKey,
    running: &dyn Fn(i32, i32) -> Option<common::grid::Water>,
    ground: &dyn Fn(i32, i32) -> Option<Ground>,
    bends: &dyn Fn(i32, i32) -> Bends,
    hollow: Option<&dyn Fn(i32, i32) -> Vec<Floor>>,
) -> SummaryMeshResult {
    /// A tile as the water beside it finds it: its ground, where that is
    /// known, and its water, where it is wet.
    type Tile = (Option<Ground>, Option<common::grid::Water>);
    /// What the water over one tile finds in each cell about it.
    type Look<'a> = &'a dyn Fn((i32, i32)) -> Tile;
    let level = |tile: Tile| tile.1.map(|w| w.surface);
    // The way a tile's water runs, on the ground; nowhere where it is
    // still or dry.
    let way_of = |tile: Tile| tile.1.and_then(|w| w.way()).map_or(Vec2::ZERO, |(x, z)| Vec2::new(x, z));
    let lattice = summary_lattice(radius);
    let region_lat = mesh_region_lattice();
    let region_id = (region_key.mn, region_key.mm);

    let origin = region_key.origin();

    let bias = level_depth_bias(radius);
    let offsets_of = |cell: (i32, i32)| corners(bends(cell.0, cell.1)).map(|corner| corner * lattice.scale as f32);
    // A surface at a step lies between that step's ground and the one
    // below it: the tiles below the step are under it, the tiles at it dry.
    let surface_y = |z: f32| height_y(crate::surface::water_under(z, 0.0)) - bias;
    // A wet tile's own surface at a corner it shares with `others`: met
    // with what water they hold. None where the tile is dry.
    let own_at = |look: Look, at: (i32, i32), others: [(i32, i32); 2]| -> Option<f32> {
        let own = level(look(at))?;
        let waters = [Some(own), level(look(others[0])), level(look(others[1]))];
        own_corner_z(waters, crate::surface::tile_walks(waters)).map(surface_y)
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
    // far it fell, from each tile it falls from.
    let centre_of = |cell: (i32, i32)| {
        let (cq, cr) = lattice.cell_center(cell);
        let (x, z) = flat_top_tile_center(cq - origin.q, cr - origin.r, 1.0);
        Vec2::new(x, z)
    };
    // A fall lands on the cells beside the one it leaves.
    let mut near: HashSet<(i32, i32)> = region_lat.tiles_in_cell(region_id).collect();
    for _ in 0..=FOAM_CELLS {
        let edge: Vec<(i32, i32)> = near.iter().flat_map(|&(q, r)| [(1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)].map(|(dq, dr)| (q + dq, r + dr))).collect();
        near.extend(edge);
    }
    let hollows: HashMap<(i32, i32), Vec<Floor>> = hollow.map_or(HashMap::new(), |hollow| near.iter().map(|&cell| (cell, hollow(cell.0, cell.1))).filter(|(_, under)| !under.is_empty()).collect());
    let open = |cell: (i32, i32)| -> Tile { (ground(cell.0, cell.1), running(cell.0, cell.1)) };
    // Every tile of a cell with water to draw over it, each with the level
    // that stands at: the sea is not drawn here.
    let wet = |cell: (i32, i32)| -> Vec<(Tile, i32)> {
        let under = hollows.get(&cell).into_iter().flatten().map(|floor| (Some(floor.ground), floor.water));
        std::iter::once(open(cell)).chain(under).filter_map(|tile| Some((tile, level(tile)?.z))).filter(|&(_, z)| z > 0).collect()
    };
    // What water at the level `at` over the tile `own` of `cell` finds in
    // another cell: the tile one afloat on it has to do with there.
    let looked = |cell: (i32, i32), own: Tile, at: i32, other: (i32, i32)| -> Tile {
        if other == cell {
            return own;
        }
        let top = open(other);
        let floor = hollows.get(&other).zip(top.0).and_then(|(under, top)| stood_under(top, under, at - 1));
        floor.map_or(top, |floor| (Some(floor.ground), floor.water))
    };
    let drawn: Vec<((i32, i32), Tile, i32)> = region_lat.tiles_in_cell(region_id).flat_map(|cell| wet(cell).into_iter().map(move |(own, z)| (cell, own, z))).collect();
    if drawn.is_empty() {
        return SummaryMeshResult::default();
    }
    let mut landings: Vec<(Vec2, f32, f32)> = Vec::new();
    for &cell in &near {
        for (own, z) in wet(cell) {
            let offsets = offsets_of(cell);
            let look: Look = &|other| looked(cell, own, z, other);
            for k in 0..6 {
                let [a, b] = CORNER_NEIGHBOURS[k];
                let (a, b) = ((cell.0 + a.0, cell.1 + a.1), (cell.0 + b.0, cell.1 + b.1));
                let Some(top) = own_at(look, cell, [a, b]) else { continue };
                for (to, third) in [(a, b), (b, a)] {
                    let Some(low) = own_at(look, to, [cell, third]).filter(|low| top - low > TOLD) else { continue };
                    if level(look(to)).is_some_and(|w| w.z > 0) {
                        landings.push((centre_of(cell) + offsets[k], low, top - low));
                    }
                }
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

    // A tile's top at a corner it shares with `others`, as it is drawn
    // there: its water's surface where it is wet, as it meets theirs;
    // else its ground's corner by the corner rule, as the ground's mesh
    // places it; over everything where unknown.
    let top_at = |look: Look, at: (i32, i32), others: [(i32, i32); 2]| -> f32 {
        if let Some(top) = own_at(look, at, others) {
            return top;
        }
        let cells = [look(at).0, look(others[0]).0, look(others[1]).0];
        match cells {
            [Some(_), Some(_), Some(_)] => own_corner_z(cells, crate::surface::tile_walks(cells)).map_or(f32::INFINITY, |z| height_y(z) - bias),
            _ => f32::INFINITY,
        }
    };
    // Whether water goes over the edge between two cells, at either end.
    let goes_over = |look: Look, from: (i32, i32), to: (i32, i32)| -> bool {
        CORNER_NEIGHBOURS.iter().any(|&[a, b]| {
            let (a, b) = ((from.0 + a.0, from.1 + a.1), (from.0 + b.0, from.1 + b.1));
            let Some(third) = (a == to).then_some(b).or((b == to).then_some(a)) else { return false };
            own_at(look, from, [to, third]).is_some_and(|top| top_at(look, to, [from, third]) < top - TOLD)
        })
    };

    for (cell, own, z) in drawn {
        let look: Look = &|other| looked(cell, own, z, other);
        let Some(w) = level(own) else { continue };
        let offsets = offsets_of(cell);
        let (cq, cr) = lattice.cell_center(cell);
        let (wx, wz) = flat_top_tile_center(cq - origin.q, cr - origin.r, 1.0);
        let y = surface_y(w.above(0));
        let way = way_of(own);
        let ci = push(&mut positions, &mut normals, &mut falls, Vec3::new(wx, y, wz), [0.0, foamed(Vec3::new(wx, y, wz))], way);
        let corners: [Vec3; 6] = std::array::from_fn(|k| {
            let [a, b] = CORNER_NEIGHBOURS[k];
            let at = own_at(look, cell, [(cell.0 + a.0, cell.1 + a.1), (cell.0 + b.0, cell.1 + b.1)]).unwrap_or(y);
            Vec3::new(wx + offsets[k].x, at, wz + offsets[k].y)
        });
        let mut idx = [0u32; 6];
        for i in 0..6 {
            // The cells sharing the corner run between them there.
            let [a, b] = CORNER_NEIGHBOURS[i];
            let between = (way + way_of(look((cell.0 + a.0, cell.1 + a.1))) + way_of(look((cell.0 + b.0, cell.1 + b.1)))).normalize_or_zero();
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
        // The three cells about corner k with their tops there, lowest
        // first, ties by position, alike from each of them.
        let ranked = |k: usize| -> [((i32, i32), f32); 3] {
            let [a, b, c] = about(k);
            let mut tops = [(a, top_at(look, a, [b, c])), (b, top_at(look, b, [a, c])), (c, top_at(look, c, [a, b]))];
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
        let mut quad = |ps: [(Vec3, [f32; 2], Vec2); 4], face: bool| {
            let base = positions.len() as u32;
            for (p, fall, course) in ps {
                push(&mut positions, &mut normals, &mut falls, p, fall, course);
            }
            (if face { &mut fall_indices } else { &mut indices }).extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        };
        // Whether the sheet falling to the cell `beyond` is one with the
        // next past corner k: where the lip turns in there, and the water
        // of the third cell goes over to `beyond` beside this one's.
        let goes_on = |k: usize, beyond: (i32, i32)| -> bool {
            let [_, a, b] = about(k);
            let third = if a == beyond { b } else { a };
            !goes_over(look, cell, third) && goes_over(look, third, beyond)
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
            let beyond = [top_at(look, ai[1], [cell, ai[2]]), top_at(look, aj[2], [cell, aj[1]])];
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
            quad([(corners[i], level, way), (corners[j], level, way), (at(fj, yj), level, way), (at(fi, yi), level, way)], false);
            let (high_i, high_j) = (yi - low_i, yj - low_j);
            let edge = offsets[i].distance(offsets[j]);
            let [past_i, past_j] = [i, j].map(|k| if goes_on(k, ai[1]) { edge } else { 0.0 });
            let (side_i, side_j) = (Vec2::new(past_i, past_j + edge), Vec2::new(past_i + edge, past_j));
            quad([(at(fi, yi), [0.0, high_i], side_i), (at(fj, yj), [0.0, high_j], side_j), (at(fj, low_j), [1.0, high_j], side_j), (at(fi, low_i), [1.0, high_i], side_i)], true);
        }
    }

    // Water does not morph: it is drawn with a plain material and no cut.
    SummaryMeshResult {
        tri_count: (indices.len() + fall_indices.len()) as u32 / 3,
        positions,
        normals,
        shut: Vec::new(),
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
/// of the camera at `camera_wx/wz` in the XZ plane.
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

#[cfg(test)]
mod tests {
    use super::*;

    /// No corner bent.
    fn straight(_: i32, _: i32) -> Bends {
        Bends::default()
    }

    /// A dry tile under another, at the level `z` with rock from `roof`.
    fn floor(z: i32, roof: i32) -> Floor {
        Floor { ground: Ground::level(z), roof: Ground::level(roof), water: None }
    }

    const REGION: MeshRegionKey = MeshRegionKey { r: 1, mn: 0, mm: 0 };

    /// The world vector of a region's origin tile.
    fn origin_of(key: MeshRegionKey) -> Vec3 {
        let o = key.origin();
        let (x, z) = flat_top_tile_center(o.q, o.r, 1.0);
        Vec3::new(x, 0.0, z)
    }

    /// The ground's vertices of the region `key` built, a face's left out,
    /// in world coordinates.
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
        for r in crate::summary::LOD_LEVELS {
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
        assert!(build_summary_mesh_region(1, REGION, &|_, _| None, &straight, None).is_none());
    }

    /// Water standing level is a flat fan over each flooded cell at its
    /// surface, half a step under the ground's height at that step, and
    /// the sea builds nothing; every face shades as the surface.
    #[test]
    fn water_is_flat_at_its_surface() {
        let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
        let unknown = |_: i32, _: i32| None;
        assert_eq!(build_water_mesh_region(0, key, &|_, _| None, &unknown, &straight, None).tri_count, 0);
        let sea = build_water_mesh_region(0, key, &|_, _| Some(0.into()), &unknown, &straight, None);
        assert_eq!(sea.tri_count, 0, "the sea is the plane's, not the region's");
        let built = build_water_mesh_region(0, key, &|q, r| ((q, r) == (0, 0)).then_some(common::grid::Water::from(4)), &|_, _| Some(Ground::level(9)), &straight, None);
        assert_eq!(built.tri_count, 6, "a fan, and nothing down an edge to a higher bank");
        let expect = height_y(4.0 - 0.5);
        assert!(built.positions.iter().all(|p| (p[1] - expect).abs() < 1e-4));
        assert!(built.normals.iter().all(|n| n[1] > 0.999), "every face shades as the surface");
        assert!(expect < height_y(4.0) && expect > height_y(3.0), "a surface at a step sits between that step's ground and the one below");
    }

    /// A bridge that climbs along its way is as thick at either end of
    /// every tile: the rock beneath runs through the bridge's own heights
    /// less its thickness, met at the corners as its top is, and the front
    /// down each side ends on it.
    #[test]
    fn a_roof_runs_with_the_ground_over_it() {
        let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
        let climbs = |q: i32| 20.0 + 0.3 * q as f64;
        let ground = |q: i32, r: i32| Some(if r.abs() <= 1 { Ground::through(climbs(q)) } else { Ground::level(2) });
        let under = |q: i32, r: i32| if r.abs() <= 1 { vec![Floor { ground: Ground::level(2), roof: Ground::through(climbs(q) - 3.0), water: None }] } else { Vec::new() };
        let built = build_summary_mesh_region(0, key, &ground, &straight, Some(&under)).unwrap();
        let at = |facing: &dyn Fn(f32) -> bool| built.positions.iter().zip(&built.normals).filter(|(_, n)| facing(n[1])).map(|(p, _)| Vec3::from(*p)).collect::<Vec<Vec3>>();
        let (tops, lids, faces) = (at(&|up| up > 1e-3), at(&|up| up < -1e-3), at(&|up| up.abs() <= 1e-3));
        let thick = height_y(3.0) - height_y(0.0);
        let over = |p: &Vec3, by: f32| tops.iter().any(|top| top.xz().distance(p.xz()) < 1e-3 && (top.y - p.y - by).abs() < 1e-3);
        assert!(!lids.is_empty() && lids.iter().all(|lid| over(lid, thick)), "the rock beneath runs apart from the top");
        // The fronts are what faces out over the lower ground.
        let feet: Vec<&Vec3> = faces.iter().filter(|p| p.y > height_y(10.0) && !over(p, 0.0)).collect();
        assert!(!feet.is_empty() && feet.iter().all(|foot| over(foot, thick)), "a front ends off the rock beneath it");
    }

    /// A lake that runs on under a roof is one surface with the open lake
    /// beside it: a fan over each tile and no fall between them. Dry under
    /// that roof, the lake falls in to the floor.
    #[test]
    fn a_lake_runs_on_under_a_roof() {
        let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
        let water = |q: i32, r: i32| ((q, r) == (0, 0)).then_some(common::grid::Water::from(6));
        let ground = |q: i32, r: i32| Some(Ground::level(match (q, r) { (0, 0) => 2, (1, 0) => 20, _ => 9 }));
        let built = |under: Option<common::grid::Water>| {
            let hollow = |q: i32, r: i32| if (q, r) == (1, 0) { vec![Floor { water: under, ..floor(2, 17) }] } else { Vec::new() };
            build_water_mesh_region(0, key, &water, &ground, &straight, Some(&hollow))
        };
        let (on, dry) = (built(Some(6.into())), built(None));
        assert_eq!((on.tri_count, on.fall_indices.len()), (12, 0), "two fans and no fall");
        let level = height_y(6.0 - 0.5);
        assert!(on.positions.iter().all(|p| (p[1] - level).abs() < 1e-4));
        let foot = dry.fall_indices.iter().map(|&i| dry.positions[i as usize][1]).fold(f32::MAX, f32::min);
        assert!((foot - height_y(2.0)).abs() < 1e-4, "it falls to {foot}");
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
        let built = build_water_mesh_region(0, key, &water, &ground, &straight, None);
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

    /// A fall's face says how far each vertex is from its sheet's sides:
    /// over a straight lip none stands between two tiles' water, and round
    /// a tile open on every side one stands at each corner.
    #[test]
    fn a_fall_knows_its_sides() {
        let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
        let courses = |water: &dyn Fn(i32, i32) -> Option<common::grid::Water>, ground: &dyn Fn(i32, i32) -> Option<Ground>| {
            let built = build_water_mesh_region(0, key, water, ground, &straight, None);
            built.fall_indices.iter().map(|&i| built.courses[i as usize]).collect::<Vec<[f32; 2]>>()
        };
        // Between banks, water at 20 falling to water at 8 on the row
        // below: one tile of it, then two side by side.
        for tiles in [1, 2] {
            let water = |q: i32, r: i32| match (q, r) {
                (q, 0) if (0..tiles).contains(&q) => Some(20.into()),
                (q, 1) if (-1..=tiles).contains(&q) => Some(8.into()),
                _ => None,
            };
            let faces = courses(&water, &|_, r| Some(Ground::level(if r == 1 { 7 } else { 30 })));
            assert!(faces.iter().any(|s| s[0].min(s[1]) == 0.0), "a fall has sides: {faces:?}");
            assert_eq!(faces.iter().any(|s| s[0].min(s[1]) > 0.0), tiles == 2, "the lip turns in between two tiles alone: {faces:?}");
        }
        let faces = courses(&|q, r| ((q, r) == (0, 0)).then(|| 20.into()), &|_, _| Some(Ground::level(7)));
        assert!(!faces.is_empty() && faces.iter().all(|s| s[0].min(s[1]) == 0.0 && s[0].max(s[1]) > 0.0), "a sheet over each edge: {faces:?}");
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
        let built = build_water_mesh_region(0, key, &water, &|_, _| Some(Ground::level(9)), &straight, None);
        assert_eq!(built.tri_count, 2 * 6, "two fans and no face between them");
        assert!(built.courses.iter().all(|c| *c == [0.0, 0.0]), "water told no course runs nowhere");
        let east = |q: i32, r: i32| water(q, r).map(|w: common::grid::Water| common::grid::Water::running(w.surface, (1.0, 0.0)));
        let run = build_water_mesh_region(0, key, &east, &|_, _| Some(Ground::level(9)), &straight, None);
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
        let tiles = [27, 27, 26].map(|z| Some(Ground::level(z)));
        let drawn = own_corner_z(tiles, crate::surface::tile_walks(tiles)).expect("all three");
        assert!(drawn < 27.0, "the corner rule draws it lower there: {drawn}");
        let built = build_water_mesh_region(0, key, &water, &ground, &straight, None);
        let reaches = built.positions.iter().any(|p| (p[1] - height_y(drawn)).abs() < 1e-4);
        assert!(reaches, "the drop reaches the ground as it is drawn at that corner, {}", height_y(drawn));
    }

    /// A region millions of tiles out is built as the same region at the
    /// world's origin, its vertices and normals bit for bit: every vector
    /// is a tile difference from the region's origin tile.
    #[test]
    fn a_region_builds_the_same_however_far_out() {
        let field = |q: i32, r: i32| Some(Ground::level(((q * 7 + r * 3).rem_euclid(11)) - 5));
        let far = MeshRegionKey { r: 1, mn: 30_000, mm: -60_000 };
        let shift = mesh_region_lattice().cell_center((far.mn, far.mm));
        let far_field = move |q: i32, r: i32| field(q - shift.0, r - shift.1);
        let near = build_summary_mesh_region(1, REGION, &field, &straight, None).unwrap();
        let out = build_summary_mesh_region(1, far, &far_field, &straight, None).unwrap();
        assert!(far.origin().r.abs() > 1_000_000, "{:?}", far.origin());
        assert_eq!(near.positions, out.positions);
        assert_eq!(near.normals, out.normals);
        assert_eq!(near.indices, out.indices);
    }

    /// A tile under the ground is drawn as the faces of the rock about
    /// it: its floor, the rock over it from beneath, and the rock on every
    /// side of one that stands alone; two side by side leave the face
    /// between them open, and where one stands a ledge over the other the
    /// face down it is drawn. The ground over it is drawn as it was.
    #[test]
    fn a_hollow_is_drawn_as_the_rock_about_it() {
        let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
        let ground = |_: i32, _: i32| Some(Ground::level(20));
        let centre = key.origin();
        let built = |under: &dyn Fn(i32, i32) -> Vec<Floor>| build_summary_mesh_region(0, key, &ground, &straight, Some(under)).unwrap();
        let solid = built(&|_, _| Vec::new());
        // Triangles facing up, level or down, by `y` over, at or under none.
        let facing = |result: &SummaryMeshResult, y: f32| result.indices.chunks(3).filter(|t| t.iter().all(|i| { let n = result.normals[*i as usize][1]; if y == 0.0 { n.abs() < 1e-3 } else { n * y > 1e-3 } })).count();

        let one = built(&|q, r| if (q, r) == (centre.q, centre.r) { vec![floor(5, 12)] } else { Vec::new() });
        assert_eq!(facing(&one, 1.0), facing(&solid, 1.0) + 6, "its floor");
        assert_eq!(facing(&one, -1.0), 6, "the rock over it");
        assert_eq!(facing(&one, 0.0), facing(&solid, 0.0) + 12, "the rock on its six sides");
        let lid = one.positions.iter().zip(&one.normals).filter(|(_, n)| n[1] < -0.5).map(|(p, _)| p[1]).fold(f32::MIN, f32::max);
        assert!((lid - height_y(12.0)).abs() < 1e-4, "the rock begins at {lid}");

        let two = built(&|q, r| if (q, r) == (centre.q, centre.r) || (q, r) == (centre.q + 1, centre.r) { vec![floor(5, 12)] } else { Vec::new() });
        assert_eq!(facing(&two, 0.0), facing(&solid, 0.0) + 20, "two side by side keep five sides each");

        // Open ground beside it that stands inside its height, over its
        // floor and under the rock over it: that ground's face runs down
        // to the floor, though the column's own ground stands far over.
        let step = |q: i32, r: i32| Some(Ground::level(if (q, r) == (centre.q + 1, centre.r) { 9 } else { 20 }));
        let beside = build_summary_mesh_region(0, key, &step, &straight, Some(&|q, r| if (q, r) == (centre.q, centre.r) { vec![floor(5, 12)] } else { Vec::new() })).unwrap();
        let spans = |t: &[u32]| { let ys: Vec<f32> = t.iter().map(|i| beside.positions[*i as usize][1]).collect(); ys.iter().any(|y| (y - height_y(9.0)).abs() < 1e-3) && ys.iter().any(|y| (y - height_y(5.0)).abs() < 1e-3) };
        assert!(beside.indices.chunks(3).any(spans), "no face from the ground beside it down to its floor");

        // One of the two standing a ledge over the other: the face down
        // it is drawn, as it is between two tiles of the open ground.
        let ledge = built(&|q, r| match (q - centre.q, r - centre.r) {
            (0, 0) => vec![floor(5, 16)],
            (1, 0) => vec![floor(9, 16)],
            _ => Vec::new(),
        });
        assert_eq!(facing(&ledge, 0.0), facing(&solid, 0.0) + 26, "the face down a ledge under the ground, and the rock it runs into on either side parted at its top");

        // Going on under ground that stands inside its height: the rock
        // between the two stands to that ground alone, and the air over
        // it is open.
        let low = |q: i32, r: i32| Some(Ground::level(if (q, r) == (centre.q + 1, centre.r) { 14 } else { 20 }));
        let window = build_summary_mesh_region(0, key, &low, &straight, Some(&|q, r| match (q - centre.q, r - centre.r) {
            (0, 0) => vec![floor(5, 18)],
            (1, 0) => vec![floor(5, 11)],
            _ => Vec::new(),
        })).unwrap();
        let rises = |t: &[u32], from: f32, to: f32| [from, to].iter().all(|&level| t.iter().any(|i| (window.positions[*i as usize][1] - height_y(level)).abs() < 1e-3));
        assert!(window.indices.chunks(3).any(|t| rises(t, 11.0, 14.0)), "the rock under that ground is drawn");
        assert!(!window.indices.chunks(3).any(|t| rises(t, 11.0, 18.0)), "rock is drawn in the open over that ground");
    }

    /// Between two columns a face stands wherever the one is rock and the other air, and nowhere
    /// else, however many hollows either has one under another.
    #[test]
    fn rock_beside_air_is_drawn_and_nothing_else() {
        let draw = |q: i32, r: i32, k: usize, most: i32| (common::cover::roll(q, r, k) * f64::from(most)) as i32;
        // Up from the lowest floor: each with its air, and the rock over that.
        let column = |q: i32, r: i32| {
            let mut floors = Vec::new();
            let mut z = draw(q, r, 0, 14);
            for k in 0..draw(q, r, 1, 4) as usize {
                let roof = z + common::grid::HEADROOM + draw(q, r, 10 + k, 40);
                floors.insert(0, floor(z, roof));
                z = roof + 1 + draw(q, r, 20 + k, 14);
            }
            (z, floors)
        };
        let rock = |(top, floors): &(i32, Vec<Floor>), z: f32| z < *top as f32 && !floors.iter().any(|floor| z > floor.ground.z as f32 && z < floor.roof.z as f32);
        // Clear of where any tile or roof of the two may meet the other's.
        let clear = |(top, floors): &(i32, Vec<Floor>), z: f32| std::iter::once(*top).chain(floors.iter().flat_map(|floor| [floor.ground.z, floor.roof.z])).all(|level| (level as f32 - z).abs() > 1.2);
        let mut between = 0;
        for key in (0..6).map(|mn| MeshRegionKey { r: 0, mn, mm: 0 }) {
            let built = build_summary_mesh_region(0, key, &|q, r| Some(Ground::level(column(q, r).0)), &straight, Some(&|q, r| column(q, r).1)).unwrap();
            let faces: Vec<[Vec3; 3]> = built.indices.chunks(3).filter(|t| built.normals[t[0] as usize][1].abs() < 0.5).map(|t| [0, 1, 2].map(|k| Vec3::from_array(built.positions[t[k] as usize]))).collect();
            let centre = key.origin();
            let middle = |q: i32, r: i32| Vec2::from(crate::geometry::flat_top_tile_center(q - centre.q, r - centre.r, 1.0));
            for (q, r) in mesh_region_lattice().tiles_in_cell((key.mn, key.mm)) {
                for (dq, dr) in [(1, 0), (0, 1), (-1, 1)] {
                    if mesh_region_lattice().cell_id(q + dq, r + dr) != (key.mn, key.mm) {
                        continue;
                    }
                    let (one, other) = (column(q, r), column(q + dq, r + dr));
                    let (at, along) = ((middle(q, r) + middle(q + dq, r + dr)) / 2.0, (middle(q + dq, r + dr) - middle(q, r)).perp().normalize());
                    let sides: Vec<[Vec2; 3]> = faces.iter().filter(|face| face.iter().all(|p| (p.xz() - at).perp_dot(along).abs() < 1e-3 && p.xz().distance(at) < 0.6)).map(|face| face.map(|p| Vec2::new((p.xz() - at).dot(along), p.y))).collect();
                    for z in (0..220).map(|k| k as f32 / 2.0 + 0.25).filter(|&z| clear(&one, z) && clear(&other, z)) {
                        let on = Vec2::new(0.07, height_y(z));
                        let within = |[a, b, c]: &[Vec2; 3]| { let turns = [(b - a).perp_dot(on - a), (c - b).perp_dot(on - b), (a - c).perp_dot(on - c)]; turns.iter().all(|t| *t >= 0.0) || turns.iter().all(|t| *t <= 0.0) };
                        let drawn = sides.iter().any(within);
                        assert_eq!(drawn, rock(&one, z) != rock(&other, z), "at level {z} between ({q}, {r}) {one:?} and the one ({dq}, {dr}) off {other:?}");
                        between += drawn as usize;
                    }
                }
            }
        }
        assert!(between > 10_000, "{between} places");
    }

    /// The sky is shut out under rock and nowhere else: whole at the
    /// middle of a tile under the ground, less at its corners where the
    /// tiles round one stand open, and not at all on the open ground.
    #[test]
    fn the_sky_is_shut_out_under_rock() {
        let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
        let centre = key.origin();
        // A floor under the ground that the open ground beside it, a
        // ledge inside its height, looks into.
        let ground = |q: i32, r: i32| Some(Ground::level(if (q, r) == (centre.q + 1, centre.r) { 5 } else { 20 }));
        let under = |q: i32, r: i32| if (q, r) == (centre.q, centre.r) || (q, r) == (centre.q - 1, centre.r) { vec![floor(5, 12)] } else { Vec::new() };
        let built = build_summary_mesh_region(0, key, &ground, &straight, Some(&under)).unwrap();
        assert_eq!(built.shut.len(), built.positions.len());
        let shut = |low: bool| built.positions.iter().zip(&built.shut).filter(move |(p, _)| (p[1] < height_y(13.0)) == low).map(|(_, shut)| *shut);
        assert!(shut(false).all(|shut| shut == 0.0), "the ground over it is shut in");
        assert!(shut(true).any(|shut| shut == 1.0), "nothing under the ground is shut in whole");
        assert!(shut(true).any(|shut| shut > 0.0 && shut < 1.0), "no light at the mouth");
        let solid = build_summary_mesh_region(0, key, &ground, &straight, None).unwrap();
        assert!(solid.shut.is_empty());
        // What stands on those floors is told the same at the same places.
        let map = crate::resources::map::Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
        let kind = crate::components::entity_type::EntityType::Decorator(Default::default());
        for (q, r) in (-3..=3).flat_map(|q| (-3..=3).map(move |r| (centre.q + q, centre.r + r))) {
            map.insert(qrz::Qrz { q, r, z: ground(q, r).unwrap().z }, kind);
            under(q, r).into_iter().for_each(|floor| map.insert_under(q, r, floor, kind));
        }
        for q in [centre.q, centre.q - 1] {
            let outline = Outline::new(crate::geometry::flat_top_tile_center(q - centre.q, 0, 1.0).into(), Bends::default());
            for at in outline.corners.iter().map(|corner| outline.middle + *corner).chain([outline.middle]) {
                let told = crate::systems::movement::shut_under(centre, at, qrz::Qrz { q, r: centre.r, z: 5 }, &map);
                let on = |(p, shut): (&[f32; 3], &f32)| Vec2::new(p[0], p[2]).distance(at) < 1e-3 && (p[1] - height_y(5.0)).abs() < 1e-2 && (shut - told).abs() < 1e-5;
                assert!(told > 0.0 && built.positions.iter().zip(&built.shut).any(on), "{told} at {at} on the floor at {q}");
            }
        }
    }

    /// A level above the tiles is a fan to a cell as the tiles are, and
    /// nothing more where its ground is flat.
    #[test]
    fn a_flat_level_is_a_fan_a_cell() {
        let result = build_summary_mesh_region(1, REGION, &|_, _| Some(Ground::level(5)), &straight, None).unwrap();
        let up = |i: &u32| result.normals[*i as usize][1] > 0.5;
        let ground = result.indices.chunks(3).filter(|t| t.iter().all(up)).count() as u32;
        assert_eq!(ground, MESH_REGION_CELLS * 6);
        assert_eq!(result.tri_count, ground, "a triangle that is no cell's ground");
        let fans = fan_vertices(REGION, &result);
        let y = fans[0].0.y;
        assert!(fans.iter().all(|(p, _)| (p.y - y).abs() < 1e-5), "flat ground is not flat");
        assert!(fans.iter().all(|(_, n)| (n.y - 1.0).abs() < 1e-5), "flat ground normals are not up");
    }

    /// Flat tiles are a fan each and nothing more: no face stands on the
    /// flat.
    #[test]
    fn flat_tiles_are_a_fan_each() {
        let key = MeshRegionKey { r: 0, mn: 0, mm: 0 };
        let result = build_summary_mesh_region(0, key, &|_, _| Some(Ground::level(5)), &straight, None).unwrap();
        assert_eq!(result.tri_count, MESH_REGION_CELLS * 6);
        // A centre to each tile and 6(R+1)² corners, each a single vertex.
        assert_eq!(fan_vertices(key, &result).len(), MESH_REGION_CELLS as usize + 6 * 10 * 10);
    }

    /// Where a level's cells all meet, its vertices stand one to a place:
    /// a centre to a cell, and a corner shared by the three round it.
    #[test]
    fn met_cells_share_their_vertices() {
        let field = |q: i32, r: i32| Some(Ground::level((q * 7 + r * 3).rem_euclid(2)));
        let result = build_summary_mesh_region(1, REGION, &field, &straight, None).unwrap();
        let fans = fan_vertices(REGION, &result);
        let places: HashSet<(i32, i32)> = fans.iter().map(|(p, _)| ((p.x * 16.0).round() as i32, (p.z * 16.0).round() as i32)).collect();
        assert_eq!(places.len(), fans.len());
        assert!(fans.len() >= MESH_REGION_CELLS as usize);
    }

    #[test]
    fn build_waits_for_every_cell_of_region_and_ring() {
        let region_lat = mesh_region_lattice();
        let hole = |q: i32, r: i32| ((q, r) != (0, 0)).then_some(Ground::level(5));
        assert!(build_summary_mesh_region(1, REGION, &hole, &straight, None).is_none(), "built with a cell missing");
        let no_ring = |q: i32, r: i32| (region_lat.cell_id(q, r) == (0, 0)).then_some(Ground::level(5));
        assert!(build_summary_mesh_region(1, REGION, &no_ring, &straight, None).is_none(), "built with the ring missing");
    }

    #[test]
    fn adjacent_regions_agree_on_shared_vertices() {
        // A varying field whose cells all reach each other, so every corner
        // is met: every vertex the two regions both place must be at the
        // same height, or the seam between them opens.
        let field = |q: i32, r: i32| Some(Ground::level((q * 7 + r * 3).rem_euclid(2)));
        let a = build_summary_mesh_region(1, REGION, &field, &straight, None).unwrap();
        let b = build_summary_mesh_region(1, MeshRegionKey { r: 1, mn: 1, mm: 0 }, &field, &straight, None).unwrap();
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

    /// A cliff: half the field 20 steps higher, far out of reach. Every
    /// level keeps each side's own corners and hangs a wall between them,
    /// so a plateau's edge is a face however far off it is drawn.
    #[test]
    fn a_cliff_is_a_wall_at_every_level() {
        let field = |q: i32, _r: i32| Some(Ground::level(if q > 0 { 20 } else { 0 }));
        for radius in [0, 1] {
            let result = build_summary_mesh_region(radius, MeshRegionKey { r: radius, mn: 0, mm: 0 }, &field, &straight, None).unwrap();
            let bias = level_depth_bias(radius);
            let (top, foot) = (height_y(20.0) - bias, height_y(0.0) - bias);
            let wall = |y: f32| result.positions.iter().zip(&result.normals).any(|(p, n)| n[1].abs() < 1e-3 && (p[1] - y).abs() < 1e-3);
            let between = result.positions.iter().zip(&result.normals).filter(|(p, n)| n[1].abs() > 1e-3 && p[1] > foot + 0.5 && p[1] < top - 0.5).count();
            assert!(wall(top) && wall(foot), "no wall spans the cliff from {top} to {foot} at {radius}");
            assert_eq!(between, 0, "a fan vertex stands partway down the cliff at {radius}");
        }
    }

    /// Where faces of a cliff share an edge, whichever tiles' they are and
    /// however the cliff is bent, they look one way at every height of it:
    /// no face is lit apart from the next, a tall one beside a ledge no more
    /// than any.
    #[test]
    fn faces_that_meet_look_one_way() {
        use crate::components::entity_type::{decorator::Decorator, EntityType};
        use crate::outline::bent::{bend, drawn};
        let map = crate::resources::map::Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
        for (q, r) in (-14..=14).flat_map(|q| (-14..=14).map(move |r| (q, r))) {
            map.insert(qrz::Qrz { q, r, z: [0, 0, 5, 6, 11][drawn(q.div_euclid(2), r.div_euclid(2), 1) as usize % 5] }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false }));
        }
        bend(&map, qrz::Qrz { q: 0, r: 0, z: 0 }, 14, 2);
        // Some of the high ground is hollow.
        let hollow = |q: i32, r: i32| if map.ground_at(q, r).is_some_and(|top| top.z == 11) && drawn(q, r, 3) % 2 == 0 { vec![floor(0, 8)] } else { Vec::new() };
        let mesh = build_summary_mesh_region(0, MeshRegionKey { r: 0, mn: 0, mm: 0 }, &|q, r| map.ground_at(q, r), &|q, r| map.bends_at(q, r), Some(&hollow)).unwrap();
        let faces = mesh.indices.chunks_exact(6).filter(|face| face.iter().all(|&i| mesh.normals[i as usize][1].abs() < 1e-3));
        let met = crate::surface::tests::faces_look_one_way(faces, &mesh.positions, &mesh.normals);
        assert!(met > 200, "{met} stretches of edges met");
    }
}
