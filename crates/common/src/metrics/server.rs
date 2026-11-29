//! The server's metrics, published every two seconds
//! (`server::plugins::metrics`).

use super::{Family, Metric};

const TOPIC: &str = "server";

crate::metrics! {
    /// The fixed tick: how many ran, the last and the longest in
    /// milliseconds, and how many overran its budget.
    TICK_COUNT = Metric::count(TOPIC, "tick_count");
    TICK_DURATION = Metric::gauge(TOPIC, "tick_duration_ms");
    TICK_PEAK = Metric::peak(TOPIC, "tick_peak_ms");
    TICK_OVERRUNS = Metric::count(TOPIC, "tick_overruns");
    /// The frame, as the tick.
    FRAME_DURATION = Metric::gauge(TOPIC, "frame_duration_ms");
    FRAME_PEAK = Metric::peak(TOPIC, "frame_peak_ms");
    FRAME_OVERRUNS = Metric::count(TOPIC, "frame_overruns");

    LOADED_HEXES = Metric::gauge(TOPIC, "loaded_hexes");
    PLAYERS = Metric::gauge(TOPIC, "connected_players");
    NPCS = Metric::gauge(TOPIC, "npc_count");
    ENGAGEMENTS = Metric::gauge(TOPIC, "spawners.active");
    /// The process in RAM, and the `Map`'s share of it; megabytes.
    MEMORY = Metric::gauge(TOPIC, "memory_mb");
    MEMORY_MAP = Metric::gauge(TOPIC, "memory_map_mb");

    /// The network over every client: bytes a second each way, the
    /// transport's clients, and each reliable channel's queue and how
    /// full its buffer is.
    NET_SENT = Metric::gauge(TOPIC, "net_sent_bps");
    NET_RECEIVED = Metric::gauge(TOPIC, "net_recv_bps");
    NET_CLIENTS = Metric::gauge(TOPIC, "net_clients");
    NET_ORDERED_BUFFER = Metric::gauge(TOPIC, "net_ord_buf_pct");
    NET_ORDERED_QUEUE = Metric::gauge(TOPIC, "net_ord_queue");
    NET_UNORDERED_BUFFER = Metric::gauge(TOPIC, "net_unord_buf_pct");
    NET_UNORDERED_QUEUE = Metric::gauge(TOPIC, "net_unord_queue");

    /// The composite: tiles cached, and how often a tile asked for was.
    TILES_CACHED = Metric::gauge(TOPIC, "evt.visible");
    TILE_HITS = Metric::gauge(TOPIC, "evt.tile_hits");
    TILE_MISSES = Metric::gauge(TOPIC, "evt.tile_misses");

    /// The async pipelines: what a task costs, how much of the task
    /// budget is spent, and what is behind it. The budget travels with
    /// them so a reader scales against the limit the server enforces.
    CHUNK_DURATION = Metric::peak(TOPIC, "chunk.dur_ms");
    CHUNK_IN_FLIGHT = Metric::gauge(TOPIC, "chunk.in_flight");
    CHUNK_PENDING = Metric::gauge(TOPIC, "chunk.pending");
    CHUNK_BUDGET = Metric::gauge(TOPIC, "chunk.budget");
    SUMMARY_DURATION = Metric::peak(TOPIC, "summary.dur_ms");
    SUMMARY_IN_FLIGHT = Metric::gauge(TOPIC, "summary.in_flight");
    SUMMARY_PENDING = Metric::gauge(TOPIC, "summary.pending");
    SUMMARY_BUDGET = Metric::gauge(TOPIC, "summary.budget");
    /// How long the oldest request not yet answered has waited, in
    /// milliseconds: a chunk a player asked for, a region a player wants.
    CHUNK_OLDEST_WAIT = Metric::gauge(TOPIC, "chunk.oldest_wait_ms");
    SUMMARY_OLDEST_WAIT = Metric::gauge(TOPIC, "summary.oldest_wait_ms");
    /// Chunks asked for that the cache held, and chunks set to generate.
    CHUNK_CACHE_HITS = Metric::count(TOPIC, "chunk.cache_hits");
    CHUNK_GENERATED = Metric::count(TOPIC, "chunk.generated");
    /// Terrain on the wire, in bytes queued to clients: chunks, and
    /// summaries.
    CHUNK_BYTES = Metric::count(TOPIC, "chunk.bytes");
    SUMMARY_BYTES = Metric::count(TOPIC, "summary.bytes");
    /// What clients were told to drop (INV-005): chunks, and summary
    /// regions.
    CHUNKS_EVICTED = Metric::count(TOPIC, "chunk.evicted");
    REGIONS_TAKEN_BACK = Metric::count(TOPIC, "summary.taken_back");
    /// Tiles players changed that are laid over what is built (INV-008).
    CHANGES_HELD = Metric::gauge(TOPIC, "changes.held");

    /// The clock guard on client-timed input (INV-007).
    INPUT_CREDIT = Metric::gauge(TOPIC, "input.credit_pct");
    INPUT_CLAMPED = Metric::count(TOPIC, "input.clamped_ms");
    INPUT_DROPS = Metric::count(TOPIC, "input.drops");
    INPUT_VIOLATIONS = Metric::count(TOPIC, "input.violations");
    INPUT_DISCONNECTS = Metric::count(TOPIC, "input.disconnects");

    SPAWN_DISC = Metric::timer("spawn_disc");
    INCREMENTAL = Metric::timer("incremental");
    CHUNK_POLL = Metric::timer("chunk_poll");
    AOI = Metric::timer("aoi");
    SEND_DO = Metric::timer("send_do");
    SUMMARY_PASS = Metric::timer("summary_pass");
    SUMMARY_DISPATCH = Metric::timer("summary_dispatch");
    SUMMARY_POLL = Metric::timer("summary_poll");

    /// What the metrics take beyond the recorder's own: the gauges
    /// gathered for a publication.
    GATHERING = Metric::timer("gathering").overhead();
}

/// Each layer of the world's stack, by its name, in the order the stack
/// evaluates them: what it has indexed, and how often a cell asked for
/// was cached.
pub static LAYER_INDEXED: Family = Metric::gauge(TOPIC, "evt.index").family();
pub static LAYER_CELL_HITS: Family = Metric::gauge(TOPIC, "evt.cell_hits").family();
pub static LAYER_CELL_MISSES: Family = Metric::gauge(TOPIC, "evt.cell_misses").family();
