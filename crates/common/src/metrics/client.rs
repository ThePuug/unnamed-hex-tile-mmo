//! The client's metrics, published twice a second by admin builds
//! (`client::plugins::diagnostics::publish`).

use super::{Family, Metric};

crate::metrics! {
    /// The frame time's p95 over the last two seconds, in milliseconds,
    /// and the frames drawn a second over the same two: the one tells a
    /// late frame, the other a rate not held.
    FRAME_P95 = Metric::gauge("frame", "p95_ms");
    FPS = Metric::gauge("frame", "fps");

    /// What the process holds in RAM, and what the OS has promised it,
    /// which is what runs out when an allocation fails; megabytes.
    WORKING = Metric::gauge("process", "memory_mb");
    COMMITTED = Metric::gauge("process", "committed_mb");
    /// Debug builds without the client's `dynamic` feature: the Rust heap,
    /// and its allocations of a megabyte or more.
    HEAP = Metric::gauge("heap", "rust_mb");
    HEAP_LARGE = Metric::gauge("heap", "large_mb");

    /// Tiles held, and where the player stands: its tile, and that in
    /// world units.
    TILES = Metric::gauge("world", "tiles");
    Q = Metric::gauge("world", "q");
    R = Metric::gauge("world", "r");
    Z = Metric::gauge("world", "z");
    WX = Metric::gauge("world", "wx");
    WY = Metric::gauge("world", "wy");
    /// The player's facing in degrees clockwise from north, and the
    /// camera's yaw in degrees, nought behind a player facing north and
    /// counter-clockwise from there: together they say what a frame was
    /// looking at, so a view can be stood in again.
    HEADING = Metric::gauge("world", "heading");
    YAW = Metric::gauge("world", "yaw");
    /// The camera's pose and what pulled it there, and how high it
    /// stands over the ground beneath it.
    CAM_ELEVATION = Metric::gauge("world", "cam_elevation");
    CAM_FOV = Metric::gauge("world", "cam_fov");
    CAM_REACH = Metric::gauge("world", "cam_reach");
    CAM_CLEARANCE = Metric::gauge("world", "cam_clearance");
    CAM_CLIMB = Metric::gauge("world", "cam_climb");
    CAM_RISE_BEHIND = Metric::gauge("world", "cam_rise_behind");
    CAM_ABOVE_GROUND = Metric::gauge("world", "cam_above_ground");

    /// The ground drawn: its triangles and meshes, and the meshes being
    /// built off the frame.
    TERRAIN_TRIS = Metric::gauge("terrain", "tris");
    TERRAIN_CHUNKS = Metric::gauge("terrain", "chunks");
    TERRAIN_ASYNC = Metric::gauge("terrain", "async_mesh");
    /// The ground's meshes as built, in megabytes.
    TERRAIN_MESH_MB = Metric::gauge("terrain", "mesh_mb");
    /// A region's mesh: the longest one took to build off the frame, in
    /// milliseconds; the regions owed a build with the task budget spent,
    /// and that budget; and the longest a region took from first being
    /// asked for to standing on screen, in seconds.
    MESH_BUILD = Metric::peak("terrain", "mesh_build_ms");
    MESH_WAITING = Metric::gauge("terrain", "mesh_waiting");
    MESH_BUDGET = Metric::gauge("terrain", "mesh_budget");
    MESH_SHOWN = Metric::peak("terrain", "mesh_shown_secs");
    /// Regions the server took back (INV-005).
    REGIONS_DROPPED = Metric::count("terrain", "regions_dropped");

    /// The cover: what each frame hands the GPU of it, and the draws that
    /// comes in, a patch each. What the GPU then finds hidden is not known
    /// here: it shows in the vertices of the passes.
    MODELS = Metric::gauge("cover", "models");
    MODEL_DRAWS = Metric::gauge("cover", "model_draws");
    CARDS = Metric::gauge("cover", "cards");
    CARD_DRAWS = Metric::gauge("cover", "card_draws");

    /// The land's shadows (`client::plugins::horizon`): how many layers of
    /// its texture were written over, the levels the last reading looked
    /// over, the seconds since it landed, whether one is being read, and
    /// the texture's megabytes.
    HORIZON_UPLOADS = Metric::count("shadows", "uploads");
    HORIZON_LEVELS = Metric::gauge("shadows", "levels");
    HORIZON_AGE = Metric::gauge("shadows", "age_secs");
    HORIZON_READING = Metric::gauge("shadows", "reading");
    HORIZON_TEXTURE = Metric::gauge("shadows", "texture_mb");

    /// The furthest the server moved the local player from where the
    /// client had it.
    CORRECTION = Metric::peak("movement", "correction_max");

    NET_BYTES = Metric::gauge("network", "bytes_per_sec");
    NET_MESSAGES = Metric::gauge("network", "messages_per_sec");

    ENTITIES = Metric::gauge("diag", "entity_count");

    /// The render thread's whole schedule, then each phase of it from
    /// the end of the one before. Presenting the frame falls inside the
    /// render phase, so under vsync that phase holds the wait for the
    /// display.
    RENDER = Metric::timer("render");
    RENDER_EXTRACT_COMMANDS = Metric::timer("render_extract_commands");
    RENDER_PREPARE_MESHES = Metric::timer("render_prepare_meshes");
    RENDER_CREATE_VIEWS = Metric::timer("render_create_views");
    RENDER_SPECIALIZE = Metric::timer("render_specialize");
    RENDER_PREPARE_VIEWS = Metric::timer("render_prepare_views");
    RENDER_QUEUE = Metric::timer("render_queue");
    RENDER_PHASE_SORT = Metric::timer("render_phase_sort");
    RENDER_PREPARE = Metric::timer("render_prepare");
    RENDER_RENDER = Metric::timer("render_render");
    RENDER_CLEANUP = Metric::timer("render_cleanup");

    /// The cover's systems on the render thread: its stands made, then
    /// queued into the depth prepass (`_z`) and the opaque pass (`_q`).
    STANDS = Metric::timer("stands");
    REGIONS = Metric::timer("regions");
    BGROUPS = Metric::timer("bgroups");
    STAND_DRAWS = Metric::timer("stand_draws");
    MODEL_Z = Metric::timer("model_z");
    MODEL_Q = Metric::timer("model_q");
    CARD_Z = Metric::timer("card_z");
    CARD_Q = Metric::timer("card_q");

    /// The land's horizons: the main thread's part each frame, and a
    /// reading's two parts off it, the ground read and the levels looked
    /// over.
    HORIZON = Metric::timer("horizon");
    HORIZON_GROUND = Metric::timer("horizon_ground");
    HORIZON_LOOKS = Metric::timer("horizon_looks");

    WRITE_DO = Metric::timer("write_do");
    READ_STREAM = Metric::timer("read_stream");
    SUMMARY_DISPATCH = Metric::timer("sum_disp");
    SUMMARY_POLL = Metric::timer("sum_poll");

    /// What the metrics take beyond the recorder's own: the census of
    /// the scene, the gauges gathered for a publication, and, where the
    /// heap is counted, the stacks walked for its large allocations.
    CENSUS = Metric::timer("census").overhead();
    GATHERING = Metric::timer("gathering").overhead();
    HEAP_TRACING = Metric::timer("heap_tracing").overhead();
}

/// Where the heap is counted, the sites holding the most of its large
/// allocations, each by the functions that made them: megabytes, and how
/// many.
pub static HEAP_SITE: Family = Metric::gauge("heap", "site").family();
pub static HEAP_SITE_COUNT: Family = Metric::gauge("heap", "site_n").family();

/// Each band of the ground's detail, by its radius.
pub static BAND_TRIS: Family = Metric::gauge("terrain", "band_tris").family();
pub static BAND_CHUNKS: Family = Metric::gauge("terrain", "band_chunks").family();

/// What the scene is counted by, a thing being one of the four: its draws,
/// the copies those stand for, and its triangles.
pub struct Counted {
    pub draws: Metric,
    pub instances: Metric,
    pub triangles: Metric,
}

pub static TERRAIN: Counted = Counted { draws: Metric::gauge("census", "draws/terrain"), instances: Metric::gauge("census", "instances/terrain"), triangles: Metric::gauge("census", "triangles/terrain") };
pub static COVER: Counted = Counted { draws: Metric::gauge("census", "draws/cover"), instances: Metric::gauge("census", "instances/cover"), triangles: Metric::gauge("census", "triangles/cover") };
pub static ACTORS: Counted = Counted { draws: Metric::gauge("census", "draws/actors"), instances: Metric::gauge("census", "instances/actors"), triangles: Metric::gauge("census", "triangles/actors") };
pub static OTHER: Counted = Counted { draws: Metric::gauge("census", "draws/other"), instances: Metric::gauge("census", "instances/other"), triangles: Metric::gauge("census", "triangles/other") };

/// Every pass the engine times, by its path: milliseconds the thread
/// encoding it spent, and the GPU.
pub static PASS_CPU: Family = Metric::gauge("diag", "pass_cpu").family();
pub static PASS_GPU: Family = Metric::gauge("diag", "pass_gpu").family();
/// The vertices each pass that draws ran its shaders for.
pub static PASS_VERTICES: Family = Metric::gauge("diag", "pass_vertices").family();
