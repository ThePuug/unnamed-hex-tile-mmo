//! The client page's panels: the frame and the render thread's share of
//! it, what the process holds, the network, the terrain about the player,
//! what each kind of thing in the scene costs to draw, the shadows, the
//! render passes, the client's timers, and what measuring all of it
//! costs. The client publishes twice a second
//! (`client::plugins::diagnostics::publish`).

use eframe::egui;

use common::{glyphs::*, metrics::client as m, numfmt::{NumFmt, Overflow, Precision}};

use crate::{panel::*, widgets::*};

const MB5: NumFmt = NumFmt { width: 5, precision: Precision::Integer, overflow: Overflow::Suffix };

/// A frame's p95 where sixty are drawn a second. A display whose refresh
/// sixty does not divide shows a frame for two refreshes or for three, three
/// of a 165 Hz one's being 18.2 ms and four 24.2: over this one came late.
const ALARM_FRAME: Alarm = Alarm { bands: &[(20.0, COLOR_NORMAL), (f64::INFINITY, COLOR_CRITICAL)] };
/// The frames drawn a second, under sixty by more than the clock's slack.
const ALARM_FPS: Alarm = Alarm { bands: &[(58.0, COLOR_CRITICAL), (f64::INFINITY, COLOR_NORMAL)] };
/// Work that has to fit in one of sixty frames a second.
const ALARM_WORK: Alarm = Alarm { bands: &[(16.667, COLOR_NORMAL), (f64::INFINITY, COLOR_CRITICAL)] };
/// A system's p95 against the frame.
const ALARM_TIMING: Alarm = Alarm { bands: &[(16.667, COLOR_NORMAL), (33.333, COLOR_WARN), (f64::INFINITY, COLOR_CRITICAL)] };
/// A draw call costs the thread that encodes it, every frame, and a wood
/// that stands in thousands of them pays for every one.
const ALARM_DRAWS: Alarm = Alarm { bands: &[(500.0, COLOR_NORMAL), (2000.0, COLOR_WARN), (f64::INFINITY, COLOR_CRITICAL)] };
const ALARM_BW: Alarm = Alarm { bands: &[(15360.0, COLOR_NORMAL), (20480.0, COLOR_WARN), (f64::INFINITY, COLOR_CRITICAL)] };
const ALARM_MSG: Alarm = Alarm { bands: &[(15.0, COLOR_NORMAL), (20.0, COLOR_WARN), (f64::INFINITY, COLOR_CRITICAL)] };

/// Seconds from a region being asked for to its mesh standing on screen.
const ALARM_SHOWN: Alarm = Alarm { bands: &[(1.0, COLOR_DIM), (4.0, COLOR_WARN), (f64::INFINITY, COLOR_CRITICAL)] };

/// A timer against a 60 fps frame.
pub const BUDGET: Budget = Budget { alarm: &ALARM_TIMING, scale: 33.0, overrun: 16.667 };

pub const PANELS: &[Panel] = &[
    Panel { label: "FRAME", column: 0, summary: frame_summary, detail: frame_detail },
    Panel { label: "MEMORY", column: 0, summary: memory_summary, detail: memory_detail },
    Panel { label: "NETWORK", column: 0, summary: network, detail: network_detail },
    Panel { label: "TERRAIN", column: 1, summary: terrain_summary, detail: terrain_detail },
    Panel { label: "RENDER", column: 1, summary: render_summary, detail: render_detail },
    Panel { label: "SHADOWS", column: 1, summary: shadows_summary, detail: shadows_detail },
    Panel { label: "PASSES", column: 2, summary: passes_summary, detail: passes_detail },
    Panel { label: "TIMINGS", column: 2, summary: timings_summary, detail: timings_detail },
    METRICS,
];

fn frame(ui: &mut egui::Ui, v: &View) {
    const FPS: NumFmt = NumFmt { width: 3, precision: Precision::Integer, overflow: Overflow::Clamp };
    let fps = v.latest(&m::FPS);
    v.row(ui, |s| {
        s.half(&format!("{:>7}", "FRAME"), COLOR_DIM);
        s.half(&format!("{:>5}{:<2}", TIME5.fmt(v.latest(&m::FRAME_P95)), "ms"), COLOR_DIM);
        s.spark(&v.history(&m::FRAME_P95), SparkScale::Fixed(33.0), &ALARM_FRAME);
        s.half(&format!("{:<2}{:<5}", GLYPH_PEAK, TIME5.fmt(v.peak(&m::FRAME_P95))), COLOR_DIM);
        s.half(&format!("ƒ{:<6}", FPS.fmt(fps)), ALARM_FPS.color(fps));
    });
}

/// The frame, and the render thread's whole schedule beside it: the frame
/// is that thread's work or the main thread's, and which decides where to
/// look.
fn frame_summary(ui: &mut egui::Ui, v: &View) {
    frame(ui, v);
    v.gauge(ui, "RENDER", &m::RENDER, &TIME5, "ms", SparkScale::Fixed(33.0), &ALARM_WORK);
}

/// The render thread's schedule a phase at a time, in the schedule's
/// order. Presenting the frame falls inside `render`, so under vsync that
/// phase holds the wait for the display.
fn frame_detail(ui: &mut egui::Ui, v: &View) {
    ui.columns(3, |cols| {
        draw_section(&mut cols[0], "FRAME", |ui| {
            frame(ui, v);
            v.row(ui, |s| {
                s.half(&format!("{:>7}", "ENTS"), COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(v.latest(&m::ENTITIES))), COLOR_DIM);
            });
        });
        draw_section(&mut cols[1], "RENDER THREAD", |ui| {
            v.timing_as(ui, "all", &m::RENDER);
            for phase in [
                &m::RENDER_EXTRACT_COMMANDS,
                &m::RENDER_PREPARE_MESHES,
                &m::RENDER_CREATE_VIEWS,
                &m::RENDER_SPECIALIZE,
                &m::RENDER_PREPARE_VIEWS,
                &m::RENDER_QUEUE,
                &m::RENDER_PHASE_SORT,
                &m::RENDER_PREPARE,
                &m::RENDER_RENDER,
                &m::RENDER_CLEANUP,
            ] {
                v.timing_as(ui, phase.name.trim_start_matches("render_"), phase);
            }
        });
    });
}

fn held(ui: &mut egui::Ui, v: &View, held: &[(&str, &common::metrics::Metric)]) {
    for &(label, metric) in held {
        let history = v.history(metric);
        if history.is_empty() {
            continue;
        }
        let ceiling = power_of_two_ceil(history.iter().copied().fold(0.0_f32, f32::max) as f64) as f32;
        v.gauge_of(ui, label, &history, &MB5, "MB", SparkScale::Fixed(ceiling), &DIM);
    }
}

/// In RAM, and promised by the OS, which is what runs out when an
/// allocation fails.
fn memory_summary(ui: &mut egui::Ui, v: &View) {
    held(ui, v, &[("WORKING", &m::WORKING), ("COMMIT", &m::COMMITTED)]);
}

/// The Rust heap beside the process where the build counts it
/// (`client::plugins::diagnostics::heap`), its allocations of a
/// megabyte or more, and the sites holding the most of those: megabytes,
/// how many, and who asked. A leak is a site whose megabytes only grow.
fn memory_detail(ui: &mut egui::Ui, v: &View) {
    draw_section(ui, "PROCESS", |ui| {
        held(ui, v, &[("WORKING", &m::WORKING), ("COMMIT", &m::COMMITTED), ("HEAP", &m::HEAP), ("LARGE", &m::HEAP_LARGE)]);
    });
    let mut sites = v.labels(&m::HEAP_SITE);
    if sites.is_empty() {
        return;
    }
    sites.sort_by(|a, b| v.latest_in(&m::HEAP_SITE, b).total_cmp(&v.latest_in(&m::HEAP_SITE, a)));
    draw_section(ui, "LARGE ALLOCATIONS", |ui| {
        for site in sites {
            v.row(ui, |s| {
                s.half(&format!("{:>5}MB", MB5.fmt(v.latest_in(&m::HEAP_SITE, site))), COLOR_DIM);
                s.half(&format!("#{:<6}", COUNT5.fmt(v.latest_in(&m::HEAP_SITE_COUNT, site))), COLOR_DIM);
                s.tail(site, COLOR_DIM);
            });
        }
    });
}

fn network(ui: &mut egui::Ui, v: &View) {
    v.gauge(ui, &format!("{:<2}NET  ", GLYPH_NET_DOWN), &m::NET_BYTES, &COUNT5, "Bs", SparkScale::Fixed(40960.0), &ALARM_BW);
    v.gauge(ui, &format!("{:<2}MSG  ", GLYPH_NET_DOWN), &m::NET_MESSAGES, &COUNT5, "/s", SparkScale::Fixed(40.0), &ALARM_MSG);
}

/// The network, and how far the server last moved the local player from
/// where the client had predicted it.
fn network_detail(ui: &mut egui::Ui, v: &View) {
    ui.columns(3, |cols| {
        draw_section(&mut cols[0], "NETWORK", |ui| {
            network(ui, v);
            v.timing(ui, &m::WRITE_DO);
        });
        draw_section(&mut cols[1], "PREDICTION", |ui| {
            v.gauge(ui, "CORRECT", &m::CORRECTION, &TIME5, "", SparkScale::Auto, &DIM);
        });
    });
}

const LOD_TRIS: NumFmt = NumFmt { width: 5, precision: Precision::Integer, overflow: Overflow::Suffix };
const LOD_CT: NumFmt = NumFmt { width: 4, precision: Precision::Integer, overflow: Overflow::Suffix };

/// What is held and drawn of the ground, and the longest a region lately
/// took from being asked for to standing on screen: terrain arriving late
/// shows there first.
fn terrain_summary(ui: &mut egui::Ui, v: &View) {
    terrain_counts(ui, v);
    v.gauge(ui, "SHOWN", &m::MESH_SHOWN, &TIME5, "s", SparkScale::Auto, &ALARM_SHOWN);
}

fn terrain_counts(ui: &mut egui::Ui, v: &View) {
    v.row(ui, |s| {
        s.half(&format!("{:>7}", "TILES"), COLOR_DIM);
        s.half(&format!("{:>5}  ", COUNT5.fmt(v.latest(&m::TILES))), COLOR_DIM);
        s.half(&format!("{:>7}", "async"), COLOR_DIM);
        s.half(&format!("{:>4}msh", LOD_CT.fmt(v.latest(&m::TERRAIN_ASYNC))), COLOR_DIM);
    });
    v.row(ui, |s| {
        s.half(&format!("{:>7}", "LoD"), COLOR_DIM);
        s.half(&format!("{:<2}{:<5}", GLYPH_TRIANGLES, LOD_TRIS.fmt(v.latest(&m::TERRAIN_TRIS))), COLOR_DIM);
        s.half(&format!("{:>4}chk", LOD_CT.fmt(v.latest(&m::TERRAIN_CHUNKS))), COLOR_DIM);
    });
}

/// Where the player stands, what is held and drawn of the ground and each
/// band of it; the systems that take it in; and its meshes: what one
/// takes to build off the frame, how long from asked for to on screen,
/// the regions owed a build against the task budget, the regions built
/// again for a revised summary and those the server took back, what the
/// meshes weigh, and the summary regions held of each level.
fn terrain_detail(ui: &mut egui::Ui, v: &View) {
    ui.columns(3, |cols| {
        draw_section(&mut cols[0], "TERRAIN", |ui| {
            const COORD: NumFmt = NumFmt { width: 7, precision: Precision::Integer, overflow: Overflow::Clamp };
            v.row(ui, |s| {
                s.quarter(&format!(" {:<2}", GLYPH_HEX), COLOR_DIM);
                for at in [&m::Q, &m::R, &m::Z] {
                    s.half(&format!("{:<7}", COORD.fmt(v.latest(at))), COLOR_DIM);
                }
                s.quarter(&format!(" {:<2}", GLYPH_GRID), COLOR_DIM);
                for at in [&m::WX, &m::WY] {
                    s.half(&format!("{:<7}", COORD.fmt(v.latest(at))), COLOR_DIM);
                }
            });
            terrain_counts(ui, v);
            // The ground among everything drawn: what it hands the
            // rasteriser, and in how many draws.
            v.row(ui, |s| {
                s.half(&format!("{:>7}", "DRAWN"), COLOR_DIM);
                s.half(&format!("{:<2}{:<5}", GLYPH_TRIANGLES, LOD_TRIS.fmt(v.latest(&m::TERRAIN.triangles))), COLOR_DIM);
                s.half(&format!("{:>4}drw", LOD_CT.fmt(v.latest(&m::TERRAIN.draws))), COLOR_DIM);
            });
            let mut bands: Vec<(u32, &str)> = v.labels(&m::BAND_TRIS).into_iter().filter_map(|band| Some((band.parse().ok()?, band))).collect();
            bands.sort();
            for (r, band) in bands {
                v.row(ui, |s| {
                    s.half(&format!("  r={r:<3}"), COLOR_DIM);
                    s.half(&format!("{:<2}{:<5}", GLYPH_TRIANGLES, LOD_TRIS.fmt(v.latest_in(&m::BAND_TRIS, band))), COLOR_DIM);
                    s.half(&format!("{:>4}chk", LOD_CT.fmt(v.latest_in(&m::BAND_CHUNKS, band))), COLOR_DIM);
                });
            }
        });
        draw_section(&mut cols[1], "WORK", |ui| {
            for timer in [&m::READ_STREAM, &m::SUMMARY_DISPATCH, &m::SUMMARY_POLL] {
                v.timing(ui, timer);
            }
        });
        draw_section(&mut cols[2], "MESHES", |ui| {
            v.gauge(ui, "BUILD", &m::MESH_BUILD, &TIME5, "ms", SparkScale::Auto, &DIM);
            v.gauge(ui, "SHOWN", &m::MESH_SHOWN, &TIME5, "s", SparkScale::Auto, &ALARM_SHOWN);
            let budget = v.latest(&m::MESH_BUDGET);
            let waiting = v.latest(&m::MESH_WAITING);
            v.row(ui, |s| {
                s.half("   wait", COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(waiting)), if waiting > 0.0 { COLOR_WARN } else { COLOR_DIM });
                s.spark(&v.history(&m::MESH_WAITING), SparkScale::Auto, &DIM);
                s.half(" budget", COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(budget)), COLOR_DIM);
            });
            v.row(ui, |s| {
                s.half("dropped", COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(v.sum(&m::REGIONS_DROPPED))), COLOR_DIM);
            });
            held(ui, v, &[("MEM", &m::TERRAIN_MESH_MB)]);
        });
    });
}

static GROUPS: [(&str, &m::Counted); 4] = [("GROUND", &m::TERRAIN), ("COVER", &m::COVER), ("ACTORS", &m::ACTORS), ("OTHER", &m::OTHER)];

/// Everything the rasteriser is handed: its triangles, and how many
/// draws they came in.
fn render_summary(ui: &mut egui::Ui, v: &View) {
    let sum = |of: fn(&m::Counted) -> &common::metrics::Metric| GROUPS.iter().map(|(_, group)| v.latest(of(group))).sum::<f64>();
    let (draws, triangles) = (sum(|group| &group.draws), sum(|group| &group.triangles));
    v.row(ui, |s| {
        s.half(&format!("{:<2}TRIS ", GLYPH_TRIANGLES), COLOR_DIM);
        s.half(&format!("{:>5}  ", COUNT5.fmt(triangles)), COLOR_DIM);
        s.half(&format!("{:>7}", "DRAWS"), COLOR_DIM);
        s.half(&format!("{:>5}  ", COUNT5.fmt(draws)), ALARM_DRAWS.color(draws));
    });
}

fn render_detail(ui: &mut egui::Ui, v: &View) {
    // A count, and the draws it came in.
    let drawn = |ui: &mut egui::Ui, what: &str, count: f64, draws: f64| {
        v.row(ui, |s| {
            s.half(&format!("{what:>7}"), COLOR_DIM);
            s.half(&format!("{:>5}  ", COUNT5.fmt(count)), COLOR_DIM);
            s.half(&format!("{:>7}", "DRAWS"), COLOR_DIM);
            s.half(&format!("{:>5}  ", COUNT5.fmt(draws)), ALARM_DRAWS.color(draws));
        });
    };
    ui.columns(3, |cols| {
        draw_section(&mut cols[0], "SCENE", |ui| {
            v.row(ui, |s| {
                s.half(&format!("{:>7}", "ENTS"), COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(v.latest(&m::ENTITIES))), COLOR_DIM);
            });
            // The cover: what it draws, and what it draws in one go. A draw
            // costs the thread that encodes it; an instance in it costs
            // nothing more.
            drawn(ui, "MODELS", v.latest(&m::MODELS), v.latest(&m::MODEL_DRAWS));
            drawn(ui, "CARDS", v.latest(&m::CARDS), v.latest(&m::CARD_DRAWS));
            // What each group hands the rasteriser. The triangles are what a
            // pass is paid in; the draws beside them say whether they came
            // in one go.
            for (what, group) in GROUPS {
                drawn(ui, what, v.latest(&group.triangles), v.latest(&group.draws));
            }
        });
        // The cover's own systems on the render thread: its stands made,
        // then queued into the depth prepass (`_z`) and the opaque pass
        // (`_q`).
        draw_section(&mut cols[1], "COVER", |ui| {
            for timer in [&m::STANDS, &m::REGIONS, &m::BGROUPS, &m::STAND_DRAWS, &m::MODEL_Z, &m::MODEL_Q, &m::CARD_Z, &m::CARD_Q] {
                v.timing(ui, timer);
            }
        });
    });
}

/// Every pass the engine times, heaviest first: its path, what the thread
/// encoding it spent, and what the GPU spent on it.
fn passes<'a>(v: &View<'a>) -> Vec<(&'a str, f64, f64)> {
    let mut paths = v.labels(&m::PASS_CPU);
    for path in v.labels(&m::PASS_GPU) {
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    let mut passes: Vec<(&str, f64, f64)> = paths.into_iter().map(|path| (path, v.latest_in(&m::PASS_CPU, path), v.latest_in(&m::PASS_GPU, path))).collect();
    passes.sort_by(|a, b| (b.1 + b.2).total_cmp(&(a.1 + a.2)));
    passes
}

const PASS_MS: NumFmt = NumFmt { width: 5, precision: Precision::Collapsing, overflow: Overflow::Suffix };

/// A pass by the last part of its path, whose tail is the telling part,
/// and the vertices it ran, where it draws.
fn pass(ui: &mut egui::Ui, v: &View, &(path, cpu, gpu): &(&str, f64, f64)) {
    let leaf = path.rsplit('/').next().unwrap_or(path);
    let vertices = v.latest_in(&m::PASS_VERTICES, path);
    let vertices = if vertices > 0.0 { format!("{:>5}{:<2}", COUNT5.fmt(vertices), "v") } else { " ".repeat(7) };
    let shown: String = leaf.chars().rev().take(24).collect::<Vec<_>>().into_iter().rev().collect();
    v.row(ui, |s| {
        s.wide(&format!("{shown:<24}{vertices}"), COLOR_DIM);
        s.half(&format!("{:>5}{:<2}", PASS_MS.fmt(cpu), "c"), COLOR_DIM);
        s.half(&format!("{:>5}{:<2}", PASS_MS.fmt(gpu), "g"), COLOR_DIM);
    });
}

/// `passes` summed under `label`, each side against the frame. The frame
/// is GPU-bound when the gpu sum nears the frame time; when it falls well
/// short, the cpu side says whether the encoding took the rest.
fn passes_sum(ui: &mut egui::Ui, v: &View, label: &str, passes: &[(&str, f64, f64)]) {
    let cpu: f64 = passes.iter().map(|p| p.1).sum();
    let gpu: f64 = passes.iter().map(|p| p.2).sum();
    v.row(ui, |s| {
        s.wide(&format!("{label:<31}"), COLOR_DIM);
        s.half(&format!("{:>5}{:<2}", PASS_MS.fmt(cpu), "c"), ALARM_WORK.color(cpu));
        s.half(&format!("{:>5}{:<2}", PASS_MS.fmt(gpu), "g"), ALARM_WORK.color(gpu));
    });
}

fn passes_summary(ui: &mut egui::Ui, v: &View) {
    let passes = passes(v);
    passes_sum(ui, v, "all passes", &passes);
    for row in passes.iter().take(HEAVIEST - 1) {
        pass(ui, v, row);
    }
}

fn passes_detail(ui: &mut egui::Ui, v: &View) {
    let passes = passes(v);
    draw_section(ui, "ALL", |ui| passes_sum(ui, v, "all passes", &passes));
    spread(ui, &passes, |ui, row| pass(ui, v, row));
}

/// The passes that draw into a shadow map, which are for what stands on
/// the ground.
fn shadow_maps<'a>(v: &View<'a>) -> Vec<(&'a str, f64, f64)> {
    passes(v).into_iter().filter(|(path, _, _)| path.contains("shadow")).collect()
}

/// What the shadows cost a frame: the shadow maps' passes, and the main
/// thread's part in keeping the land's horizons, which is its texture
/// written again where a reading changed it.
fn shadows_summary(ui: &mut egui::Ui, v: &View) {
    passes_sum(ui, v, "shadow maps", &shadow_maps(v));
    v.gauge(ui, "LAND", &m::HORIZON, &TIME5, "ms", SparkScale::Fixed(BUDGET.scale), &ALARM_TIMING);
}

/// The shadow maps a pass at a time; and the land's horizons
/// (`client::plugins::horizon`): the main thread's part, a reading's two
/// parts off the frame, the ground read and the levels looked over, how
/// many levels the last reading looked over and how long ago it landed,
/// how often the texture was uploaded whole, and its size.
fn shadows_detail(ui: &mut egui::Ui, v: &View) {
    ui.columns(3, |cols| {
        draw_section(&mut cols[0], "SHADOW MAPS", |ui| {
            let maps = shadow_maps(v);
            passes_sum(ui, v, "shadow maps", &maps);
            for row in &maps {
                pass(ui, v, row);
            }
        });
        draw_section(&mut cols[1], "LAND", |ui| {
            v.timing_as(ui, "frame", &m::HORIZON);
            v.timing_as(ui, "read ground", &m::HORIZON_GROUND);
            v.timing_as(ui, "read looks", &m::HORIZON_LOOKS);
            let reading = v.latest(&m::HORIZON_READING) > 0.5;
            v.row(ui, |s| {
                s.half(" LEVELS", COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(v.latest(&m::HORIZON_LEVELS))), COLOR_DIM);
                s.half(&format!("{:>7}", "age"), COLOR_DIM);
                s.half(&format!("{:>5}{:<2}", TIME5.fmt(v.latest(&m::HORIZON_AGE)), "s"), COLOR_DIM);
                s.half(if reading { "reading" } else { "       " }, COLOR_NORMAL);
            });
            v.row(ui, |s| {
                s.half("UPLOADS", COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(v.sum(&m::HORIZON_UPLOADS))), COLOR_DIM);
                s.spark(&v.history(&m::HORIZON_UPLOADS), SparkScale::Auto, &DIM);
                s.half(&format!("{:>5}MB", TIME5.fmt(v.latest(&m::HORIZON_TEXTURE))), COLOR_DIM);
            });
        });
    });
}
