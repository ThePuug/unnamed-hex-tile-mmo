//! The server page's panels: its frame and fixed tick, memory and network;
//! the input guard; the terrain it generates and serves, the async
//! pipelines and the event stack's caches; its timers; the world; and
//! what measuring all of it costs. The server
//! publishes every two seconds (`server::plugins::metrics`).

use eframe::egui;

use common::{glyphs::*, metrics::{server as m, Metric}, numfmt::{NumFmt, Overflow, Precision}};

use crate::{panel::*, widgets::*};

/// Byte rates and sizes.
const RATE5: NumFmt = NumFmt { width: 5, precision: Precision::Collapsing, overflow: Overflow::Suffix };
const OVERRUN: NumFmt = NumFmt { width: 1, precision: Precision::Integer, overflow: Overflow::Clamp };

/// A tick or system against the fixed tick's budget.
const ALARM_TIMING: Alarm = Alarm { bands: &[(100.0, COLOR_NORMAL), (125.0, COLOR_WARN), (f64::INFINITY, COLOR_CRITICAL)] };

/// INV-007: the credit a client's own timing is spent against. It falling
/// is a client ahead of real time; clamped milliseconds are the movement
/// refused for it.
const ALARM_CREDIT: Alarm = Alarm { bands: &[(10.0, COLOR_CRITICAL), (50.0, COLOR_WARN), (f64::INFINITY, COLOR_DIM)] };

/// A timer against the fixed tick.
pub const BUDGET: Budget = Budget { alarm: &ALARM_TIMING, scale: 125.0, overrun: 125.0 };

pub const PANELS: &[Panel] = &[
    Panel { label: "SYSTEM", column: 0, summary: pace, detail: system_detail },
    Panel { label: "INPUT", column: 0, summary: credit, detail: input_detail },
    Panel { label: "TERRAIN", column: 1, summary: terrain_summary, detail: terrain_detail },
    Panel { label: "TIMINGS", column: 1, summary: timings_summary, detail: timings_detail },
    Panel { label: "WORLD", column: 2, summary: population, detail: world_detail },
    METRICS,
];

/// The frame and the fixed tick, and the rate the fixed schedule is
/// actually holding.
fn pace(ui: &mut egui::Ui, v: &View) {
    // A count is summed and reset each publication, so one carries the
    // ticks of its interval, not a running total.
    let ticks = v.a_second(v.latest(&m::TICK_COUNT));
    for (label, peak, overruns, rate) in [("FRAME", &m::FRAME_PEAK, &m::FRAME_OVERRUNS, None), ("TICK", &m::TICK_PEAK, &m::TICK_OVERRUNS, Some(ticks))] {
        v.row(ui, |s| {
            s.half(&format!("{label:>7}"), COLOR_DIM);
            s.half(&format!("{:>5}{:<2}", TIME5.fmt(v.latest(peak)), "ms"), COLOR_DIM);
            s.spark(&v.history(peak), SparkScale::Fixed(125.0), &ALARM_TIMING);
            s.half(&format!("{:<2}{:<5}", GLYPH_PEAK, TIME5.fmt(v.peak(peak))), COLOR_DIM);
            let over = v.sum(overruns);
            s.quarter(&format!("{}{:<2}", OVERRUN.fmt(over), GLYPH_OVERRUN), ANY.color(over));
            if let Some(rate) = rate {
                s.half(&format!("{:>5}{:<2}", TIME5.fmt(rate), "/s"), COLOR_DIM);
            }
        });
    }
}

fn system_detail(ui: &mut egui::Ui, v: &View) {
    ui.columns(3, |cols| {
        draw_section(&mut cols[0], "SYSTEM", |ui| {
            pace(ui, v);
            // The process, and the Map's share of it
            let memory = v.history(&m::MEMORY);
            let ceiling = power_of_two_ceil(memory.iter().copied().fold(0.0_f32, f32::max) as f64) as f32;
            v.row(ui, |s| {
                s.half(&format!("{:>7}", "MEM"), COLOR_DIM);
                s.half(&format!("{:>5}{:<2}", RATE5.fmt(v.latest(&m::MEMORY)), "MB"), COLOR_DIM);
                s.spark(&memory, SparkScale::Fixed(ceiling), &DIM);
                s.half("    map", COLOR_DIM);
                s.half(&format!("{:>5}{:<2}", RATE5.fmt(v.latest(&m::MEMORY_MAP)), "MB"), COLOR_DIM);
            });
            for (glyph, rate) in [(GLYPH_NET_UP, &m::NET_SENT), (GLYPH_NET_DOWN, &m::NET_RECEIVED)] {
                v.gauge(ui, &format!("{glyph:<2}NET  "), rate, &RATE5, "Bs", SparkScale::Auto, &DIM);
            }
            // Each reliable channel: the queue behind it, and how full its
            // buffer is
            const CHAN_QUEUE: NumFmt = NumFmt { width: 5, precision: Precision::Integer, overflow: Overflow::Suffix };
            const CHAN_BUF: NumFmt = NumFmt { width: 5, precision: Precision::Collapsing, overflow: Overflow::Clamp };
            for (label, queue, buffer) in [("ORD", &m::NET_ORDERED_QUEUE, &m::NET_ORDERED_BUFFER), ("UNORD", &m::NET_UNORDERED_QUEUE, &m::NET_UNORDERED_BUFFER)] {
                v.row(ui, |s| {
                    s.half(&format!("{label:>7}"), COLOR_DIM);
                    s.half(&format!("{:>5}{:<2}", CHAN_QUEUE.fmt(v.latest(queue)), "B"), COLOR_DIM);
                    s.spark(&v.history(queue), SparkScale::Auto, &DIM);
                    s.half(&format!("{:>7}", "buf%"), COLOR_DIM);
                    s.half(&format!("{:>5}  ", CHAN_BUF.fmt(v.latest(buffer))), COLOR_DIM);
                });
            }
        });
    });
}

fn credit(ui: &mut egui::Ui, v: &View) {
    const PCT5: NumFmt = NumFmt { width: 5, precision: Precision::Collapsing, overflow: Overflow::Clamp };
    let credit = v.latest(&m::INPUT_CREDIT);
    v.row(ui, |s| {
        s.half(" CREDIT", COLOR_DIM);
        s.half(&format!("{:>5}{:<2}", PCT5.fmt(credit), " %"), ALARM_CREDIT.color(credit));
        s.spark(&v.history(&m::INPUT_CREDIT), SparkScale::Fixed(100.0), &ALARM_CREDIT);
        s.half("  clamp", COLOR_DIM);
        let clamped = v.sum(&m::INPUT_CLAMPED);
        s.half(&format!("{:>5}{:<2}", TIME5.fmt(clamped), "ms"), ANY.color(clamped));
    });
}

fn input_detail(ui: &mut egui::Ui, v: &View) {
    ui.columns(3, |cols| {
        draw_section(&mut cols[0], "INPUT", |ui| {
            credit(ui, v);
            let violations = v.sum(&m::INPUT_VIOLATIONS);
            let disconnects = v.latest(&m::INPUT_DISCONNECTS);
            v.row(ui, |s| {
                s.half("   VIOL", COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(violations)), ANY.color(violations));
                s.spark(&v.history(&m::INPUT_VIOLATIONS), SparkScale::Auto, &ANY);
                s.half("   drop", COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(v.latest(&m::INPUT_DROPS))), COLOR_DIM);
                s.half("     dc", COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(disconnects)), ANY.color(disconnects));
            });
        });
    });
}

/// A pipeline: its label, a task's duration, the tasks in flight, the
/// work waiting, its task budget, and how long its oldest request has
/// waited.
const PIPELINES: [(&str, &Metric, &Metric, &Metric, &Metric, &Metric); 2] = [
    ("CHUNK", &m::CHUNK_DURATION, &m::CHUNK_IN_FLIGHT, &m::CHUNK_PENDING, &m::CHUNK_BUDGET, &m::CHUNK_OLDEST_WAIT),
    ("SUMMRY", &m::SUMMARY_DURATION, &m::SUMMARY_IN_FLIGHT, &m::SUMMARY_PENDING, &m::SUMMARY_BUDGET, &m::SUMMARY_OLDEST_WAIT),
];

/// A request's wait, in milliseconds, against a second and four.
const ALARM_WAIT: Alarm = Alarm { bands: &[(1000.0, COLOR_DIM), (4000.0, COLOR_WARN), (f64::INFINITY, COLOR_CRITICAL)] };

/// How long each pipeline's oldest request has waited, which is terrain
/// late to a client, and how often a tile asked of the stack was cached.
fn terrain_summary(ui: &mut egui::Ui, v: &View) {
    for (label, .., oldest) in PIPELINES {
        v.gauge(ui, label, oldest, &TIME5, "ms", SparkScale::Fixed(4000.0), &ALARM_WAIT);
    }
    composite(ui, v);
}

/// The terrain the server generates and serves. Each pipeline: what one
/// task costs, how many slots of its budget are spent and how much work
/// is behind them, and how long its oldest request has waited; a full
/// queue is not a fault, a full queue with a growing wait is. Of the
/// chunks asked for, how many the cache held and how many were set to
/// generate. The stack: the composite, then each layer in the
/// order the stack evaluates them, which is the order the server first
/// records them in. And the streaming: the tiles the `Map` holds and
/// what they weigh, the terrain's bytes sent a second, what clients were
/// told to drop, the tiles players changed that are laid over all of it,
/// and the systems that do it.
fn terrain_detail(ui: &mut egui::Ui, v: &View) {
    ui.columns(3, |cols| {
        draw_section(&mut cols[0], "PIPELINES", |ui| {
            for (label, duration, in_flight, pending, budget, oldest) in PIPELINES {
                v.gauge(ui, label, duration, &TIME5, "ms", SparkScale::Auto, &DIM);
                v.gauge(ui, " oldest", oldest, &TIME5, "ms", SparkScale::Fixed(4000.0), &ALARM_WAIT);
                let budget = v.latest(budget);
                let spent = budget > 0.0 && v.latest(in_flight) >= budget;
                v.row(ui, |s| {
                    s.half("  queue", COLOR_DIM);
                    s.half(&format!("{:>5}  ", COUNT5.fmt(v.latest(in_flight))), if spent { COLOR_WARN } else { COLOR_DIM });
                    s.spark(&v.history(in_flight), SparkScale::Fixed(budget.max(1.0) as f32), &DIM);
                    s.half("   wait", COLOR_DIM);
                    s.half(&format!("{:>5}  ", COUNT5.fmt(v.latest(pending))), COLOR_DIM);
                });
            }
            let (hits, generated) = (v.sum(&m::CHUNK_CACHE_HITS), v.sum(&m::CHUNK_GENERATED));
            v.row(ui, |s| {
                s.half("  cache", COLOR_DIM);
                s.half(&format!("{:<2}{:>2}%  ", GLYPH_CACHE, percent(hits, generated)), COLOR_DIM);
                s.spark(&v.history(&m::CHUNK_GENERATED), SparkScale::Auto, &DIM);
                s.half("    gen", COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(generated)), COLOR_DIM);
            });
        });
        draw_section(&mut cols[1], "STACK", |ui| {
            composite(ui, v);
            for layer in v.labels(&m::LAYER_INDEXED) {
                let cells = percent(v.latest_in(&m::LAYER_CELL_HITS, layer), v.latest_in(&m::LAYER_CELL_MISSES, layer));
                v.row(ui, |s| {
                    s.half(&fit_half(layer), COLOR_DIM);
                    s.half("indexed", COLOR_DIM);
                    s.half(&format!("{:>5}  ", COUNT5.fmt(v.latest_in(&m::LAYER_INDEXED, layer))), COLOR_DIM);
                    s.half(&format!("{:<2}{:>2}%  ", GLYPH_CACHE, cells), COLOR_DIM);
                });
            }
        });
        draw_section(&mut cols[2], "STREAMING", |ui| {
            v.row(ui, |s| {
                s.half(&format!("{:>7}", "#HEX"), COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(v.latest(&m::LOADED_HEXES))), COLOR_DIM);
                s.half("    map", COLOR_DIM);
                s.half(&format!("{:>5}{:<2}", RATE5.fmt(v.latest(&m::MEMORY_MAP)), "MB"), COLOR_DIM);
            });
            for (label, bytes) in [("CHUNK", &m::CHUNK_BYTES), ("SUMMRY", &m::SUMMARY_BYTES)] {
                let rate: Vec<f32> = v.history(bytes).iter().map(|&sent| v.a_second(sent as f64) as f32).collect();
                v.gauge_of(ui, &format!("{:<2}{label:<5}", GLYPH_NET_UP), &rate, &RATE5, "Bs", SparkScale::Auto, &DIM);
            }
            v.row(ui, |s| {
                s.half("EVICTED", COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(v.sum(&m::CHUNKS_EVICTED))), COLOR_DIM);
                s.half("regions", COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(v.sum(&m::REGIONS_TAKEN_BACK))), COLOR_DIM);
                s.half("changed", COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(v.latest(&m::CHANGES_HELD))), COLOR_DIM);
            });
            for timer in [&m::SPAWN_DISC, &m::INCREMENTAL, &m::CHUNK_POLL, &m::SUMMARY_PASS, &m::SUMMARY_DISPATCH, &m::SUMMARY_POLL] {
                v.timing(ui, timer);
            }
        });
    });
}

fn population(ui: &mut egui::Ui, v: &View) {
    v.row(ui, |s| {
        for (label, count) in [("#PLR", &m::PLAYERS), ("#NPC", &m::NPCS), ("#HEX", &m::LOADED_HEXES)] {
            s.half(&format!("{label:>7}"), COLOR_DIM);
            s.half(&format!("{:>5}  ", COUNT5.fmt(v.latest(count))), COLOR_DIM);
        }
    });
}

fn world_detail(ui: &mut egui::Ui, v: &View) {
    ui.columns(3, |cols| {
        draw_section(&mut cols[0], "WORLD", |ui| {
            population(ui, v);
            // The transport's clients beside the lobby's players: the two
            // disagreeing is a connection half torn down.
            let players = v.latest(&m::PLAYERS);
            let clients = v.latest(&m::NET_CLIENTS);
            v.row(ui, |s| {
                s.half(&format!("{:>7}", "#CONN"), COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(clients)), if clients == players { COLOR_DIM } else { COLOR_WARN });
                s.half(&format!("{:>7}", "#SPWN"), COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(v.latest(&m::ENGAGEMENTS))), COLOR_DIM);
            });
        });
    });
}

fn percent(hits: f64, misses: f64) -> u32 {
    if hits + misses > 0.0 { ((hits / (hits + misses) * 100.0) as u32).min(99) } else { 0 }
}

/// The composite: tiles cached, and how often a tile was.
fn composite(ui: &mut egui::Ui, v: &View) {
    v.row(ui, |s| {
        s.half("       ", COLOR_DIM);
        s.half(" cached", COLOR_DIM);
        s.half(&format!("{:>5}  ", COUNT5.fmt(v.latest(&m::TILES_CACHED))), COLOR_DIM);
        s.half(&format!("{:<2}{:>2}%  ", GLYPH_CACHE, percent(v.latest(&m::TILE_HITS), v.latest(&m::TILE_MISSES))), COLOR_DIM);
    });
}
