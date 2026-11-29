//! What a read of the water takes: a cell of any level.

/// A cell of any level as a reader takes it.
#[derive(Clone, Debug)]
pub struct Cell {
    /// Its height, and its dry height: its ground before any cut.
    pub z: f64,
    pub zd: f64,
    /// Its ground and cut before they are rounded to its height: `z` is
    /// this to the nearest level.
    pub fine: f64,
    /// Water's cut below the dry ground.
    pub cut: f64,
    /// The height the surface of the water standing over the cell runs
    /// through, in levels: a river's sloping floor, a lake's level, and
    /// the sea's, zero, over the sea ([`super::Level::sea`]). The level
    /// the water stands at is this rounded.
    pub water: Option<f64>,
    /// How far that water falls a tile along its course, in levels: a
    /// river's graded fall, and nothing over a lake or dry ground.
    pub fall: f64,
    /// The way that water runs, along its river's course, as far as the
    /// course's next point lies; nowhere over a lake or dry ground.
    pub run: (f64, f64),
    /// Which of its nine children stand under its level's water above the
    /// sea, a bit to each ([`super::Level::wparts`]).
    pub wet_parts: u16,
}
