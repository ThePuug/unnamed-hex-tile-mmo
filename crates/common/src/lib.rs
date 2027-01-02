pub mod adjustment;
pub mod biome;
pub mod body;
pub mod building;
pub mod camera;
pub mod corner;
pub mod cover;
pub mod den;
pub mod exact;
pub mod gathering;
pub mod glyphs;
pub mod grid;
pub mod hex_lattice;
pub mod horizon;
pub mod hex_spatial_grid;
pub mod kit;
pub mod level;
pub mod look;
pub mod metrics;
pub mod mount;
pub mod network;
pub mod numfmt;
pub mod plane;
pub mod rock;
pub mod settings;
pub mod shaping;
pub mod summary;
pub mod throw;
pub mod timers;
pub use biome::Biome;
pub use cover::{boulder_sway, sway, Content, Cover, Sway, SITES, SITE_SLOTS, SLOT_JITTER, SLOT_SHARE, SLOT_TOWARD, TILE_SLOTS};
pub use gathering::{Material, Stack, Stackable};
pub use hex_lattice::HexLattice;
pub use hex_spatial_grid::HexSpatialGrid;
pub use plane::{hex_to_world, world_to_hex};
pub use timers::quantile;
pub use rock::Rock;
pub use tinyvec::ArrayVec;

/// The calendar's zone: Eastern European Time, UTC+2 without summer time,
/// whatever zone the server runs in, so every server keeps one calendar
/// and no clock jumps an hour at a summer-time change. Every time the store
/// keeps is read by it.
pub const CALENDAR_OFFSET_SECS: i32 = 2 * 3600;
