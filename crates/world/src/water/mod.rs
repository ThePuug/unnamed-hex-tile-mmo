//! Water (`design/water-layer.md`): a landmass's rivers decided once over
//! the whole of it, and every level's ground carved from them as it is
//! read ([`bake`]).
//!
//! The ground is read on hex levels, each three times finer than the one
//! above, down to the tiles: a level's cell is centred on a tile, and a
//! read on a level stands on that cell. The rivers are routed on one
//! level, [`bake::GRAIN`] tiles to a cell, and belong to no level: a cell
//! of any is the ground at its centre cut by the valley of every river in
//! reach, a channel as wide as its flow makes it, its water standing at
//! its floor, and the walls rising from its bed ([`cut`]). So a river lies where it lies at every level, and nothing is
//! routed twice.
//!
//! What follows here is what both go by: how much land begins a channel,
//! how a channel falls at grade, and how far drainage cuts under ground.

pub mod bake;
pub mod carve;
pub mod geom;
pub mod terrain;
mod cut;

pub use cut::Course;

/// How the water layer cuts.
#[derive(Clone, Copy, Debug)]
pub struct Params {
    /// The flow at which a trough's bed is a trunk's, in tiles of full rain.
    pub catchment_full: f64,
    /// The catchment at which a channel begins to cut, and a trough is born,
    /// in the softest rock on a slope of [`HEAD_SLOPE`], in tiles: where
    /// every channel's graded profile falls from ([`graded_slope`]).
    pub cut_from: f64,
    /// A wall's slope in the softest rock, in steps per tile: walkable.
    pub wall: f64,
    /// How far water reads lines from a cell, in cells of the level.
    pub ring: f64,
    /// Whether water cuts: off, the ground is the layers' alone, the
    /// counterfactual that tells water's faces from the rest.
    pub water: bool,
}

impl Default for Params {
    fn default() -> Self {
        Params { catchment_full: 400_000.0, cut_from: 4_000.0, wall: 1.0, ring: RING, water: true }
    }
}

/// What the water layer reads of the ground at one tile.
#[derive(Clone, Copy, Debug)]
pub struct Point {
    /// The ground's height, in steps.
    pub height: f64,
    /// The erodibility of the rock.
    pub erodibility: f64,
    /// The age of the plate, 0 to 1.
    pub age: f64,
    /// The sky's moisture: the rain each tile adds to the water draining
    /// from it, one the shore's lowland's.
    pub moisture: f64,
    /// Whether the plate it stands on is the ocean's: where that ground
    /// lies below the sea's level, it is the sea.
    pub ocean: bool,
}

/// What the water layer is seeded with: the ground at any tile.
pub trait Ground: Sync {
    fn at(&self, q: i64, r: i64) -> Point;
    /// The ground's height alone, where nothing else of the point is read.
    fn height(&self, q: i64, r: i64) -> f64 {
        self.at(q, r).height
    }
    /// Whether the plate there is the ocean's, where nothing else is read.
    fn ocean(&self, q: i64, r: i64) -> bool {
        self.at(q, r).ocean
    }
}

/// How far water reads lines from a cell, in cells of the level: what one
/// ring of its deform cell, 27 of the level's cells wide, clears.
pub const RING: f64 = 15.588_457_268_119_896;
/// The least erodible rock, whose walls stand at [`WALL_HARDEST`].
pub const HARDEST: f64 = 0.3;
/// The steepest a wall stands, in the hardest rock, in steps per tile.
pub const WALL_HARDEST: f64 = 3.0;
/// The slope at which a channel begins at [`cut_head`]'s catchment, in
/// steps per tile: a walkable wall in the softest rock.
pub const HEAD_SLOPE: f64 = 1.0;
/// The catchment at which a trough is born at a level, on rock of
/// `erodibility` falling `slope` steps per tile: where a channel begins
/// there, [`cut_head`] at [`HEAD_SLOPE`] and growing as the square of how
/// much flatter the ground is, since a channel begins where catchment ×
/// slope² reaches a threshold, but no flatter than [`FLAT_SLOPE`]; and
/// never less than two of the level's cells, the narrowest trough a level
/// resolves.
pub fn head_of(w: i64, erodibility: f64, slope: f64, p: &Params) -> f64 {
    (cut_head(erodibility, p) * (HEAD_SLOPE / slope.max(FLAT_SLOPE)).powi(2)).max(2.0 * (w * w) as f64)
}

/// The slope below which a channel begins at the catchment it would at
/// this one, in steps per tile, a gradient of about a tenth: on flatter
/// ground water gathers until the ground is saturated, and a channel
/// begins where enough land drains, whatever the slope.
pub const FLAT_SLOPE: f64 = 0.2;

/// The catchment at which a channel begins to cut on rock of
/// `erodibility`: a hard rock needs proportionally more water.
pub fn cut_head(erodibility: f64, p: &Params) -> f64 {
    p.cut_from / erodibility.max(0.05)
}

/// How steeply a channel carrying `catchment` tiles falls at grade on rock
/// of `erodibility`, in steps per tile: the channel head's law, catchment
/// × slope² at [`cut_head`], held along the whole course, so a channel
/// falls at [`HEAD_SLOPE`] where it begins and flattens as the square root
/// of the water it gathers, steeper in harder rock (stream power at steady
/// state, a concavity of one half).
pub fn graded_slope(catchment: f64, erodibility: f64, p: &Params) -> f64 {
    let head = cut_head(erodibility, p);
    HEAD_SLOPE * (head / catchment.max(head)).sqrt()
}

/// Drainage's floor under dry ground at `elevation`: cut toward its
/// river's graded profile `graded` as far as its plate's age has carried
/// erosion, never above the ground, and never deeper than a wall at the
/// rock's slope climbs over `room` tiles, the distance to the divide of the
/// basin it drains. Where the profile stands above the ground the river is
/// at grade and cuts nothing: the lowland's. A profile not known cuts
/// nothing.
pub fn drained(elevation: f64, graded: f64, age: f64, erodibility: f64, room: f64, p: &Params) -> f64 {
    let cut = (elevation - graded).max(0.0) * crate::tectonic::aged(age);
    elevation - cut.min(wall_slope(erodibility, p.wall) * room)
}

/// Water's wall slope in rock of an erodibility: `wall` in the softest,
/// rising to [`WALL_HARDEST`] in the hardest.
pub fn wall_slope(erodibility: f64, wall: f64) -> f64 {
    let hard = ((1.0 - erodibility) / (1.0 - HARDEST)).clamp(0.0, 1.0);
    wall + (WALL_HARDEST - wall) * hard
}

/// A level's width, and its cells' first index and one past its last along
/// i and along j.
pub type Bounds = (i64, (i64, i64), (i64, i64));

#[cfg(test)]
mod tests {
    use super::*;

    /// A channel falls at the head's slope where it begins, flatter the more
    /// water it gathers, and steeper in harder rock.
    #[test]
    fn a_graded_channel_flattens_downstream_and_stands_steeper_in_hard_rock() {
        let p = Params::default();
        assert_eq!(graded_slope(cut_head(1.0, &p), 1.0, &p), HEAD_SLOPE);
        assert_eq!(graded_slope(1.0, 1.0, &p), HEAD_SLOPE);
        let mut last = HEAD_SLOPE;
        for catchment in [1e4, 1e5, 1e6, 1e7, 1e8] {
            let s = graded_slope(catchment, 1.0, &p);
            assert!(s < last, "{catchment} tiles fall at {s}, no flatter than {last}");
            assert!(graded_slope(catchment, HARDEST, &p) > s);
            last = s;
        }
    }

    /// A floor never stands above its ground, cuts nothing where the river
    /// is at grade, cuts deeper the older its plate, and no deeper than its
    /// walls climb from the nearer divide.
    #[test]
    fn a_floor_cuts_toward_its_profile_by_age_and_within_its_room() {
        let p = Params::default();
        assert_eq!(drained(40.0, 50.0, 1.0, 1.0, 100.0, &p), 40.0);
        assert_eq!(drained(40.0, f64::NAN, 1.0, 1.0, 100.0, &p), 40.0);
        let (young, old) = (drained(200.0, 20.0, 0.0, 1.0, 1e9, &p), drained(200.0, 20.0, 1.0, 1.0, 1e9, &p));
        assert!(old < young && young < 200.0 && old >= 20.0);
        assert_eq!(drained(200.0, 20.0, 1.0, 1.0, 5.0, &p), 200.0 - wall_slope(1.0, p.wall) * 5.0);
    }
}
