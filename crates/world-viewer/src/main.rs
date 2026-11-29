//! World viewer: the event stack, one event's published index, or one
//! event's own output, rendered to an image, with what each layer cost.
//!
//! Three kinds of view of the world, and a view of it is one of them. A composite view draws
//! what the stack composes at each tile, read through the composite and
//! nothing else. An index view draws what one event published, read from the
//! registry through `Composite::with_indexes` once the tiles under the
//! viewport are materialised. A layer view draws what one event's query
//! returned at each tile, read through `Composite::outputs_at`. Nothing
//! reads a layer's functions directly (INV-009). The stack built here is the
//! server's stack, so same seed, same image. Which views exist, and when one
//! is added or removed, is the README. The hubs view is of no layer: it
//! draws a scenario of hearths as the game's own rule settles it (`hubs`).

use std::collections::HashMap;
use std::time::Instant;

use clap::Parser;
use rapid_qoi::{Colors, Qoi};
use rayon::prelude::*;

use world::events::Composite;
use world::events::motion::{BoundaryRegime, BoundarySegment, MarginClass, PlateBoundaryIndex};
use world::events::thrusting::CONVERGENCE_FULL;
use world::events::forest;
use world::events::plates::{unwarp, PlateEdgeIndex};
use world::lattice::node_world;

mod hubs;
mod summaries;
mod view3d;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layer {
    /// Composite: height on the terrain shader's ramp, with slope shading.
    Elevation,
    /// Composite: the ground lit from the north-west, grey, so a cut a few
    /// z deep reads where the ramp shows one colour.
    Hillshade,
    /// Layer: one event's own height, `--event`'s, red where it raises and
    /// blue where it cuts, over whatever is drawn beneath.
    Contribution,
    /// Plate index: every edge of the plate graph along its chain, coasts white and interior edges grey, a dot at each seed.
    Edges,
    /// Motion index: plate boundaries, drawn by what the motion resolves
    /// them to.
    Boundaries,
    /// Motion index: the deformation fronts, the convergent edges' chains facing the overriding plate.
    Fronts,
    /// Composite: each tile's cover over whatever is drawn beneath, the
    /// canopy's green by how many sites it fills and the kinds' shares.
    Forest,
    /// Stand index: the density the stands give each position, in four
    /// plain bands over whatever is drawn beneath, open ground showing it.
    Stands,
    /// A scenario: `--hearth`'s hearths settled into hubs by the game's
    /// rule, their cores, influence and what took what in, over whatever
    /// is drawn beneath.
    Hubs,
}

/// Every view by its command-line name. The one list: parsing, the help text
/// and the error message all read it.
const LAYERS: &[(&str, Layer)] = &[
    ("elevation", Layer::Elevation),
    ("hillshade", Layer::Hillshade),
    ("contribution", Layer::Contribution),
    ("plate-edges", Layer::Edges),
    ("boundaries", Layer::Boundaries),
    ("thrusting-fronts", Layer::Fronts),
    ("forest", Layer::Forest),
    ("stands", Layer::Stands),
    ("hubs", Layer::Hubs),
];

impl Layer {
    fn name(self) -> &'static str {
        LAYERS.iter().find(|(_, l)| *l == self).map(|(n, _)| *n).unwrap()
    }
}

fn layer_names() -> String {
    LAYERS.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")
}

fn layer_help() -> String {
    format!(
        "Comma-separated views drawn bottom to top. Available: {}",
        layer_names()
    )
}

fn parse_layers(s: &str) -> Vec<Layer> {
    s.split(',')
        .map(|name| {
            let name = name.trim();
            LAYERS
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, l)| *l)
                .unwrap_or_else(|| {
                    eprintln!("Unknown layer: {name:?}. Valid: {}", layer_names());
                    std::process::exit(1);
                })
        })
        .collect()
}

#[derive(Parser)]
#[command(name = "world-viewer", about = "Render world event composite to image")]
struct Cli {
    /// Center x in world coordinates
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    center_x: f64,

    /// Center y in world coordinates
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    center_y: f64,

    /// Viewport radius in world units
    #[arg(long, default_value_t = 15000.0)]
    radius: f64,

    #[arg(long)]
    output: Option<String>,

    /// Output image format: qoi or png
    #[arg(long, default_value = "qoi")]
    format: String,

    /// World units per pixel
    #[arg(long, default_value_t = 8.0)]
    scale: f64,

    #[arg(long, default_value_t = 0x9E3779B97F4A7C15)]
    seed: u64,

    /// Read each tile's height before it was rounded to a level, where the
    /// world keeps one, in place of the level
    #[arg(long)]
    fine: bool,

    #[arg(long, default_value = "elevation", help = layer_help())]
    layers: String,

    /// The event the `contribution` view draws, by its name in the stack
    #[arg(long)]
    event: Option<String>,

    /// The tile the view centres on, `<q>,<r>`, or `+<q>,<r>` counted
    /// from the haven's, in place of the world coordinates; the `hubs` view centres on the haven where neither
    /// is given
    #[arg(long, allow_hyphen_values = true)]
    centre: Option<String>,

    /// A hearth of the `hubs` view's scenario, `<q>,<r>` or
    /// `<q>,<r>:<players>` with that many at home at it; repeated, in the
    /// order they are built. A `+` before the tile counts it from the
    /// haven's. A hearth named again changes how many are at home at it
    #[arg(long, allow_hyphen_values = true)]
    hearth: Vec<String>,

    /// With the `hubs` view, one picture for each hearth built, in order,
    /// so a hub is seen growing and taking another in
    #[arg(long)]
    steps: bool,

    /// Render as the client draws a distance band: summaries of this
    /// radius (0 is the tiles; the water layer is 1, 4, 13, 40), each read from
    /// its seven sample tiles through the whole stack, ground, water and
    /// canopy, in place of the views, with the cost logged. What a band
    /// costs, and what survives it.
    #[arg(long)]
    lod: Option<u32>,

    /// With `--lod`, each river of the band's level drawn along its course
    /// at its bed's width, in place of the parts' wetness; a summary wet in
    /// every part, a lake, is still drawn whole
    #[arg(long)]
    courses: bool,
}

// ── Color helpers ──

fn lerp_rgb(a: (f64, f64, f64), b: (f64, f64, f64), t: f64) -> (f64, f64, f64) {
    let t = t.clamp(0.0, 1.0);
    (
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

/// Darken by local steepness, so relief reads as relief rather than as colour
/// alone. Height is the ramp's job — this only shades.
///
/// The threshold is a share of the ceiling per tile: a belt climbing its full
/// [`thickening::OROGEN_MAX_RISE`] across one half-width averages under half
/// a z per tile, so a tile stepping several z is genuinely steep ground.
fn slope_shade(base: (f64, f64, f64), slope: f64) -> (f64, f64, f64) {
    const STEEP_PER_TILE: f64 = 4.0;
    let t = (slope / STEEP_PER_TILE).clamp(0.0, 0.6);
    lerp_rgb(base, (0.30, 0.25, 0.20), t)
}

/// Convergence magnitude that saturates a boundary's colour and width. Above
/// the bulk of the distribution, so ordinary boundaries stay legible against
/// each other instead of all clipping to full intensity.
const BOUNDARY_FULL_SCALE: f64 = 0.25;

/// Boundaries read by what the motion resolves them to.
///
/// Hue carries the one thing the layer is being judged on — whether a chain of
/// boundaries holds one sign along its length — so the sign owns it outright
/// and transform-dominance is drawn as a dash instead of a colour. Margins take
/// their own two hues, because whether a coast carries a range or a plain is
/// the other question being validated.
fn boundary_color(seg: &BoundarySegment) -> [u8; 3] {
    match seg.margin {
        MarginClass::Active => [255, 130, 20],  // orange — arc margin
        // Violet: a passive margin has to be visibly absent, which means a hue
        // no other class uses and one that reads on both the sea and the land.
        MarginClass::Passive => [175, 140, 210],
        MarginClass::Interior => {
            let t = (seg.convergence.abs() / BOUNDARY_FULL_SCALE).clamp(0.0, 1.0);
            if seg.convergence > 0.0 {
                [255, (110.0 - 70.0 * t) as u8, (110.0 - 90.0 * t) as u8]
            } else {
                [(110.0 - 90.0 * t) as u8, (150.0 - 30.0 * t) as u8, 255]
            }
        }
    }
}

/// The water layer's level a picture reads the world at: the widest whose cells
/// are no wider than a pixel, the tiles where a pixel is narrower than
/// three of them. A pixel wider than a tile shows one reading whatever is
/// read, and reading a tile for it makes the water layer build every tile round
/// it; the level as wide as the pixel is the same ground, built once.
fn level_for(scale: f64) -> i64 {
    [243, 81, 27, 9, 3].into_iter().find(|&w| w as f64 <= scale).unwrap_or(1)
}

/// The tile a position is read at on the level `level` wide: the centre of
/// that level's cell it lies in, its own tile at the tiles.
fn read_at(wx: f64, wy: f64, level: i64) -> (i32, i32) {
    let (q, r) = world::world_to_hex(wx, wy);
    if level == 1 {
        return (q, r);
    }
    let (i, j) = world::water::geom::cube_round(q as f64 / level as f64, r as f64 / level as f64);
    ((i * level) as i32, (j * level) as i32)
}

/// Logs how high the land in view stands: its highest tile, and the share
/// of it above each hundred z-levels.
fn report_heights(elevations: impl Iterator<Item = f64>) {
    let mut land: Vec<f64> = elevations.filter(|z| *z > 0.0).collect();
    if land.is_empty() {
        return;
    }
    land.sort_by(f64::total_cmp);
    let top = land[land.len() - 1];
    log::info!("Heights: {} land tiles in view, the highest at {top:.0} z; the share above each height:", land.len());
    for line in (100..top as usize).step_by(100) {
        let over = land.len() - land.partition_point(|z| *z <= line as f64);
        log::info!("  {line:>5} z: {:>6.2}%", 100.0 * over as f64 / land.len() as f64);
    }
}

fn main() {
    // `world-viewer 3d …` is the live view (`view3d`), which brings its own
    // log.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("3d") {
        let rest = std::iter::once(args[0].clone()).chain(args[2..].iter().cloned()).collect();
        return view3d::run(rest);
    }
    if args.get(1).map(String::as_str) == Some("summaries") {
        return summaries::run(&args[2..]);
    }
    // The world's tracing spans reach the log where the workspace builds
    // `tracing` with `log`: one line a tile, unless silenced.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,tracing::span=off")).init();
    let mut cli = Cli::parse();
    let layers = parse_layers(&cli.layers);
    let haven = common_bevy::haven::launch();
    let centre = cli.centre.as_deref().map(|spec| {
        let (spec, from) = spec.strip_prefix('+').map_or((spec, (0, 0)), |rest| (rest, (haven.q, haven.r)));
        let (q, r) = hubs::Hearth::parse(spec).unwrap_or_else(|e| {
            eprintln!("--centre: {e}");
            std::process::exit(1);
        }).tile;
        (q + from.0, r + from.1)
    });
    if let Some((q, r)) = centre.or(layers.contains(&Layer::Hubs).then_some((haven.q, haven.r)).filter(|_| cli.center_x == 0.0 && cli.center_y == 0.0)) {
        (cli.center_x, cli.center_y) = common::hex_to_world(q, r);
    }
    let hearths: Vec<hubs::Hearth> = cli
        .hearth
        .iter()
        .map(|spec| {
            let (spec, from) = spec.strip_prefix('+').map_or((spec.as_str(), (0, 0)), |rest| (rest, (haven.q, haven.r)));
            let hearth = hubs::Hearth::parse(spec).unwrap_or_else(|e| {
                eprintln!("--hearth: {e}");
                std::process::exit(1);
            });
            hubs::Hearth { tile: (hearth.tile.0 + from.0, hearth.tile.1 + from.1), ..hearth }
        })
        .collect();

    let scale = cli.scale.max(0.5);
    let origin_x = cli.center_x - cli.radius;
    let origin_y = cli.center_y - cli.radius;
    let diameter = cli.radius * 2.0;
    let width = (diameter / scale) as u32;
    let height = width;
    let w = width as usize;
    let h = height as usize;

    let layer_names: Vec<&str> = layers.iter().map(|l| l.name()).collect();

    log::info!(
        "world-viewer: center=({},{}) radius={} scale={} seed={:#x} layers=[{}] -> {}x{}",
        cli.center_x,
        cli.center_y,
        cli.radius,
        scale,
        cli.seed,
        layer_names.join(","),
        width,
        height
    );


    if let Some(r) = cli.lod {
        let t = Instant::now();
        let buf = render_summaries(&cli, w, h, scale, r);
        log::info!("LoD: {}x{} in {:.2}s", w, h, t.elapsed().as_secs_f64());
        save(&cli, &buf, width, height);
        return;
    }

    let needs_boundaries = layers.contains(&Layer::Boundaries);

    // The whole stack, in the order the server builds it, so what the viewer
    // draws is what the world generates.
    let composite = Composite::standard(cli.seed);

    // ── Phase 1: Materialize unique hex tiles visible in the pixel grid ──

    // Each pixel maps to a world coordinate → nearest hex tile. At scale=8,
    // ~8 pixels share one hex tile, so the unique tile count ≈ w*h/64.
    // We collect unique tiles by scanning pixel positions, not by iterating
    // the full hex bounding box (which would be billions of tiles at large radii).
    // A layer's own output is read at a tile, so the contribution view
    // reads the tiles whatever a pixel's width.

    let lap = Instant::now();
    let level = if layers.contains(&Layer::Contribution) { 1 } else { level_for(scale) };
    let mut tile_set: std::collections::HashSet<(i32, i32)> = std::collections::HashSet::new();
    for py in 0..h {
        for px in 0..w {
            let wx = origin_x + (px as f64) * scale;
            let wy = origin_y + (py as f64) * scale;
            tile_set.insert(read_at(wx, wy, level));
        }
    }

    // The hubs view alone reads no world, and waits on none
    let alone = layers.iter().all(|&layer| layer == Layer::Hubs);
    let coords: Vec<(i32, i32)> = if alone { Vec::new() } else { tile_set.into_iter().collect() };
    log::info!("Materializing {} unique cells of the level {level} wide (from {}x{} pixels)...", coords.len(), w, h);

    // The layer the contribution view reads, by its place in the stack.
    let contributor = layers.contains(&Layer::Contribution).then(|| {
        let names: Vec<String> = composite.drain_metrics().layers.into_iter().map(|l| l.name).collect();
        let Some(name) = &cli.event else {
            eprintln!("The contribution view needs --event, one of: {}", names.join(", "));
            std::process::exit(1);
        };
        names.iter().position(|n| n == name).unwrap_or_else(|| {
            eprintln!("Unknown event: {name:?}. The stack: {}", names.join(", "));
            std::process::exit(1);
        })
    });

    // Materializing the tiles deforms every layer under them, which is what
    // fills the indexes the marker layers below read. Each tile is the
    // composed elevation and cover, and the contributor's own height.
    let fine = cli.fine;
    let ground = |v: &world::events::TileView| if fine { v.fine.unwrap_or(v.elevation) } else { v.elevation };
    let tile_cache: HashMap<(i32, i32), (f64, common::Cover, f64)> = match contributor {
        Some(layer) => coords
            .iter()
            .map(|&(q, r)| {
                let (v, outputs) = composite.outputs_at(q, r);
                let delta = outputs[layer].1.as_ref().map_or(0.0, |o| o.elevation_delta);
                ((q, r), (ground(&v), v.cover, delta))
            })
            .collect(),
        None if level == 1 => composite
            .tiles_at(&coords)
            .into_iter()
            .map(|((q, r), v)| ((q, r), (ground(&v), v.cover, 0.0)))
            .collect(),
        None => {
            // The level's cells are made ready together, then each is read
            // standing on its own ground.
            let cells: Vec<(i64, i64)> = coords.iter().map(|&(q, r)| (q as i64 / level, r as i64 / level)).collect();
            composite.warm_level(level, &cells);
            let composite = &composite;
            coords
                .par_iter()
                .map(|&(q, r)| {
                    let v = composite.tile_on(level, q, r);
                    ((q, r), (ground(&v), v.cover, 0.0))
                })
                .collect()
        }
    };

    let tile_secs = lap.elapsed().as_secs_f64();
    log::info!(
        "Tiles: {} in {tile_secs:.2}s ({:.0} tiles/s)",
        coords.len(),
        coords.len() as f64 / tile_secs
    );
    report_cost(&composite);
    report_heights(tile_cache.values().map(|t| t.0));

    // The contribution view's full scale: the largest the layer reaches in view.
    let full_delta = tile_cache.values().map(|t| t.2.abs()).fold(0.0f64, f64::max);
    if contributor.is_some() {
        let (raised, cut) = tile_cache.values().fold((0, 0), |(up, down), t| (up + (t.2 > 0.0) as usize, down + (t.2 < 0.0) as usize));
        log::info!(
            "Contribution of {}: {raised} tiles raised, {cut} cut, of {}; full colour at {full_delta:.1} z, by its square root",
            cli.event.as_deref().unwrap_or_default(),
            tile_cache.len(),
        );
    }

    // The tile under each pixel's height, which the slope is read across.
    let heights: Vec<f64> = (0..h)
        .flat_map(|py| (0..w).map(move |px| (px, py)))
        .map(|(px, py)| {
            let (q, r) = read_at(origin_x + px as f64 * scale, origin_y + py as f64 * scale, level);
            tile_cache.get(&(q, r)).map_or(0.0, |t| t.0)
        })
        .collect();

    // ── Phase 2: Read indexes for marker layers ──

    let edges: Vec<world::tectonic::Edge> = if layers.contains(&Layer::Edges) {
        composite.with_indexes(|indexes| {
            indexes
                .get::<PlateEdgeIndex>()
                .map(|idx| idx.cells.values().flat_map(|v| v.iter().cloned()).collect())
                .unwrap_or_default()
        })
    } else {
        vec![]
    };

    let boundaries: Vec<BoundarySegment> = if needs_boundaries {
        composite.with_indexes(|indexes| {
            indexes
                .get::<PlateBoundaryIndex>()
                .map(|idx| idx.cells.values().flat_map(|v| v.iter().cloned()).collect())
                .unwrap_or_default()
        })
    } else {
        vec![]
    };

    // Every convergent edge the deformed cells resolved, for the overlay:
    // its chain, the way onto the overriding plate, and its convergence.
    let fronts: Vec<(Vec<(f64, f64)>, (f64, f64), f64)> = if layers.contains(&Layer::Fronts) {
        composite.with_indexes(|indexes| {
            indexes
                .get::<PlateBoundaryIndex>()
                .map(|idx| {
                    idx.cells
                        .values()
                        .flat_map(|v| v.iter())
                        .filter(|s| s.regime() == BoundaryRegime::Convergent)
                        .map(|s| {
                            let over = s.overriding();
                            let (mx, my) = s.mid();
                            let (dx, dy) = (over.wx - mx, over.wy - my);
                            let l = dx.hypot(dy).max(1.0);
                            let chain = drawn_chain(&s.edge.chain, cli.seed);
                            (chain, (dx / l, dy / l), (s.convergence / CONVERGENCE_FULL).clamp(0.0, 1.0))
                        })
                        .collect()
                })
                .unwrap_or_default()
        })
    } else {
        vec![]
    };

    // Every stand the deformed cells published, as the tiles read them.
    let stands: Option<forest::Reach> = layers.contains(&Layer::Stands).then(|| {
        composite.with_indexes(|indexes| {
            let all: Vec<forest::Stand> = indexes
                .get::<forest::StandIndex>()
                .map(|idx| idx.cells.values().flat_map(|c| c.stands.iter().cloned()).collect())
                .unwrap_or_default();
            forest::Reach::new(all.into_iter())
        })
    });
    let stands = stands.as_ref();

    // ── Phase 3: Render pixels (parallel by row) ──

    let lap = Instant::now();
    let tc = &tile_cache;
    let heights = &heights;
    let layer_slice = &layers;
    let seed = cli.seed;
    let pixels: Vec<[u8; 3]> = (0..h)
        .into_par_iter()
        .flat_map(|py| {
            (0..w)
                .map(move |px| {
                    let wx = origin_x + (px as f64) * scale;
                    let wy = origin_y + (py as f64) * scale;
                    let (q, r) = read_at(wx, wy, level);

                    let (elevation, cover, delta) = tc.get(&(q, r)).copied().unwrap_or((0.0, common::Cover::NONE, 0.0));

                    let mut color = (0.0f64, 0.0, 0.0);

                    for &layer in layer_slice {
                        match layer {
                            Layer::Elevation => {
                                // The composite surface, on the same ramp the
                                // terrain shader uses: dense stops through the
                                // substrate's 45 z of freeboard, then eight more
                                // out to the orogen ceiling at 1,200.
                                color = orogen_ramp(elevation);
                                if elevation > 0.0 {
                                    let (dx, dy) = slope_at(heights, w, h, px, py, scale);
                                    color = slope_shade(color, dx.hypot(dy));
                                }
                            }
                            Layer::Hillshade => {
                                let lit = hillshade(heights, w, h, px, py, scale);
                                color = (lit, lit, lit);
                            }
                            Layer::Contribution => {
                                color = contribution_color(color, delta, full_delta);
                            }
                            Layer::Forest => {
                                color = cover_color(color, cover);
                            }
                            Layer::Stands => {
                                if let Some(reach) = stands {
                                    color = stand_color(color, reach.at(wx, wy).0);
                                }
                            }
                            _ => {} // marker layers rendered as dot overdraw
                        }
                    }

                    [
                        (color.0 * 255.0).min(255.0) as u8,
                        (color.1 * 255.0).min(255.0) as u8,
                        (color.2 * 255.0).min(255.0) as u8,
                    ]
                })
                .collect::<Vec<_>>()
        })
        .collect();

    log::info!("Pixels: {} in {:.2}s", w * h, lap.elapsed().as_secs_f64());

    let mut buf: Vec<u8> = pixels.into_flattened();

    // ── Phase 4: Marker overlays ──

    let set_pixel = |buf: &mut Vec<u8>, x: i32, y: i32, rgb: [u8; 3]| {
        if x >= 0 && x < w as i32 && y >= 0 && y < h as i32 {
            let off = (y as usize * w + x as usize) * 3;
            buf[off] = rgb[0];
            buf[off + 1] = rgb[1];
            buf[off + 2] = rgb[2];
        }
    };

    let draw_dot = |buf: &mut Vec<u8>, dwx: f64, dwy: f64, radius: i32, rgb: [u8; 3]| {
        let cx = ((dwx - origin_x) / scale) as i32;
        let cy = ((dwy - origin_y) / scale) as i32;
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx * dx + dy * dy <= radius * radius {
                    set_pixel(buf, cx + dx, cy + dy, rgb);
                }
            }
        }
    };

    // `dash` of 0 draws solid; anything else leaves every other run of that many
    // pixels blank.
    let draw_line = |buf: &mut Vec<u8>,
                     x0: f64, y0: f64, x1: f64, y1: f64,
                     half_width: i32, dash: i32, rgb: [u8; 3]| {
        let px0 = (x0 - origin_x) / scale;
        let py0 = (y0 - origin_y) / scale;
        let px1 = (x1 - origin_x) / scale;
        let py1 = (y1 - origin_y) / scale;
        let steps = (px1 - px0).abs().max((py1 - py0).abs()).ceil().max(1.0) as i32;
        for i in 0..=steps {
            if dash > 0 && (i / dash) % 2 == 1 { continue; }
            let t = i as f64 / steps as f64;
            let x = (px0 + (px1 - px0) * t).round() as i32;
            let y = (py0 + (py1 - py0) * t).round() as i32;
            for dy in -half_width..=half_width {
                for dx in -half_width..=half_width {
                    set_pixel(buf, x + dx, y + dy, rgb);
                }
            }
        }
    };

    if needs_boundaries {
        // Each edge is drawn along its chain, where the layers above read
        // it through the warp.
        for seg in &boundaries {
            let rgb = boundary_color(seg);
            let strong = (seg.convergence.abs() / BOUNDARY_FULL_SCALE).clamp(0.0, 1.0);
            let hw = (strong * 2.0).round() as i32;
            let dash = if seg.regime() == BoundaryRegime::Transform {
                (3.0 / scale).max(2.0) as i32
            } else {
                0
            };
            for w in drawn_chain(&seg.edge.chain, seed).windows(2) {
                draw_line(&mut buf, w[0].0, w[0].1, w[1].0, w[1].1, hw, dash, rgb);
            }
            // Vergence tick from the edge's midpoint toward the plate going
            // under. White so the side reads independently of the edge's hue.
            if seg.vergence_x != 0.0 || seg.vergence_y != 0.0 {
                let (mx, my) = seg.mid();
                let tick = seg.edge.length() * 0.22;
                draw_line(
                    &mut buf,
                    mx, my,
                    mx + seg.vergence_x * tick, my + seg.vergence_y * tick,
                    0, 0, [255, 255, 255],
                );
            }
        }
        let tally = |f: &dyn Fn(&BoundarySegment) -> bool| {
            boundaries.iter().filter(|s| f(s)).count()
        };
        log::info!(
            "Boundaries: {} segments — {} convergent, {} divergent, {} transform-dominant; \
             margins {} active / {} passive",
            boundaries.len(),
            tally(&|s| s.regime() == BoundaryRegime::Convergent),
            tally(&|s| s.regime() == BoundaryRegime::Divergent),
            tally(&|s| s.regime() == BoundaryRegime::Transform),
            tally(&|s| s.margin == MarginClass::Active),
            tally(&|s| s.margin == MarginClass::Passive),
        );
        log::info!(
            "  legend: red=convergent, blue=divergent (width and saturation by magnitude), \
             orange=active margin, violet=passive margin; dashed=transform-dominant; \
             white tick=vergence, on the steep flank"
        );
    }


    if layers.contains(&Layer::Fronts) {
        // The front as a line, with a tick into the belt so the side reads.
        for (chain, (tx, ty), converge) in &fronts {
            for w in chain.windows(2) {
                draw_line(&mut buf, w[0].0, w[0].1, w[1].0, w[1].1, 0, 0, [255, 235, 90]);
            }
            for &(x0, y0) in chain.iter().skip(1).step_by(2) {
                let tick = 60.0 + 240.0 * converge;
                draw_line(&mut buf, x0, y0, x0 + tx * tick, y0 + ty * tick, 0, 0, [255, 235, 90]);
            }
        }
        log::info!("Fronts: {} convergent edges; ticks point onto the overriding plate, longer for a harder edge", fronts.len());
    }

    if layers.contains(&Layer::Edges) {
        // A coast in white, an interior edge in grey, each along its chain
        // where a tile reads it; a dot at every plate seed.
        let dot_r = (4.0 / scale).max(2.0) as i32;
        let mut seeds: std::collections::HashSet<world::tectonic::PlateId> = std::collections::HashSet::new();
        for e in &edges {
            let rgb = if e.is_coast() { [240, 240, 240] } else { [140, 140, 140] };
            for w in drawn_chain(&e.chain, seed).windows(2) {
                draw_line(&mut buf, w[0].0, w[0].1, w[1].0, w[1].1, 0, 0, rgb);
            }
            for p in [&e.a, &e.b] {
                if seeds.insert(p.id) {
                    draw_dot(&mut buf, p.wx, p.wy, dot_r, if p.continental { [255, 50, 50] } else { [50, 90, 255] });
                }
            }
        }
        log::info!("Plate edges: {} edges, {} coasts; red seeds continental, blue oceanic", edges.len(), edges.iter().filter(|e| e.is_coast()).count());
    }

    if layers.contains(&Layer::Hubs) {
        // The scenario settled whole, or a picture for each hearth built
        let from = if cli.steps { 0 } else { hearths.len() };
        for count in from..=hearths.len() {
            let settled = hubs::settle((haven.q, haven.r), &hearths, count);
            let mut pixels = buf.clone();
            hubs::draw(&mut hubs::Canvas { buf: &mut pixels, w, h, origin: (origin_x, origin_y), scale }, &settled, &hearths[..count]);
            log::info!("Hubs with {count} of {} hearths built:", hearths.len());
            hubs::report(&settled);
            if cli.steps {
                save_step(&cli, &pixels, width, height, count);
            } else {
                buf = pixels;
            }
        }
        log::info!(
            "  legend: a hub's core filled and outlined in its hue; its reach outlined thin; influence a white wash; dotted, the core each hearth would hold alone; white dots hearths, a ringed dot each hub's centre; gold, the haven: its point and its guarded ground"
        );
        if cli.steps {
            return;
        }
    }

    save(&cli, &buf, width, height);
}

/// Saves step `step` of a run of pictures beside where the one picture
/// would go, its number before the extension.
fn save_step(cli: &Cli, buf: &[u8], width: u32, height: u32, step: usize) {
    let ext = if cli.format == "png" { "png" } else { "qoi" };
    let base = cli.output.clone().unwrap_or_else(|| format!("world.{ext}"));
    let (stem, ext) = base.rsplit_once('.').unwrap_or((&base, ext));
    let stepped = Cli { output: Some(format!("{stem}-{step:02}.{ext}")), format: cli.format.clone(), layers: cli.layers.clone(), event: None, centre: None, hearth: Vec::new(), ..*cli };
    save(&stepped, buf, width, height);
}

/// A chain as a tile sees it: each segment in eight, every point moved to
/// where a tile stands to read it, since the layers read the chain through
/// the plate layer's warp and the drawn line has to lie on what they draw.
fn drawn_chain(chain: &[world::lattice::NodeKey], seed: u64) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(8 * chain.len());
    for (i, w) in chain.windows(2).enumerate() {
        let (x0, y0) = node_world(w[0]);
        let (x1, y1) = node_world(w[1]);
        let last = if i + 2 == chain.len() { 8 } else { 7 };
        for k in 0..=last {
            let t = k as f64 / 8.0;
            out.push(unwarp(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, seed));
        }
    }
    out
}

/// Encode an RGB buffer in the requested format. The default output name
/// follows the format, so `world.qoi` and `world.png` never hold the other's
/// bytes.
fn save(cli: &Cli, buf: &[u8], width: u32, height: u32) {
    let output = cli.output.clone().unwrap_or_else(|| match cli.format.as_str() {
        "png" => "world.png".to_string(),
        _ => "world.qoi".to_string(),
    });

    let lap = Instant::now();
    match cli.format.as_str() {
        "png" => {
            image::save_buffer(&output, buf, width, height, image::ColorType::Rgb8)
                .expect("Failed to save PNG");
        }
        _ => {
            let encoded = Qoi {
                width,
                height,
                colors: Colors::Rgb,
            }
            .encode_alloc(buf)
            .expect("QOI encode failed");
            std::fs::write(&output, &encoded).expect("Failed to write QOI");
        }
    }
    log::info!("Encode: {:.2}s", lap.elapsed().as_secs_f64());
    log::info!("Saved {output}");
}

// ── Colour ──────────────────────────────────────────────────────────────────

/// Mirrors the terrain shader's elevation ramp above the sea, so a viewer
/// render and the game read the same heights the same way. See
/// `assets/shaders/terrain.wesl` for what each stop is anchored to. Below
/// the sea the game draws water over the same sand; a render has no water,
/// so the sea floor wears the sea's blues by its depth: pale over the
/// shoreface, one light blue across the shelf to its edge, and from there
/// darker the deeper, so a coast's shelf shows as a band of its own width.
fn orogen_ramp(z: f64) -> (f64, f64, f64) {
    if z < 0.0 {
        let stops = [
            (-world::SEA_MAX_DEPTH, (0.02, 0.05, 0.22)),
            (-4.0 * world::SHELF_EDGE_DEPTH, (0.06, 0.16, 0.45)),
            (-1.2 * world::SHELF_EDGE_DEPTH, (0.10, 0.30, 0.62)),
            (-world::SHELF_EDGE_DEPTH, (0.30, 0.62, 0.80)),
            (-world::SHOREFACE_DEPTH, (0.42, 0.74, 0.84)),
            (0.0, (0.72, 0.90, 0.88)),
        ];
        if z <= stops[0].0 {
            return stops[0].1;
        }
        for pair in stops.windows(2) {
            let ((a, ca), (b, cb)) = (pair[0], pair[1]);
            if z < b {
                return lerp_rgb(ca, cb, (z - a) / (b - a));
            }
        }
        return stops[5].1;
    }
    const STOPS: [(f64, (f64, f64, f64)); 11] = [
        (5.0, (0.824, 0.784, 0.588)),
        (20.0, (0.314, 0.627, 0.314)),
        (45.0, (0.290, 0.580, 0.290)),
        (120.0, (0.353, 0.569, 0.267)),
        (300.0, (0.510, 0.510, 0.196)),
        (600.0, (0.549, 0.431, 0.216)),
        (800.0, (0.471, 0.392, 0.275)),
        (950.0, (0.510, 0.490, 0.471)),
        (1050.0, (0.647, 0.635, 0.620)),
        (1150.0, (0.863, 0.863, 0.863)),
        (1200.0, (1.0, 1.0, 1.0)),
    ];
    if z <= STOPS[0].0 { return STOPS[0].1 }
    for i in 0..STOPS.len() - 1 {
        let (a, ca) = STOPS[i];
        let (b, cb) = STOPS[i + 1];
        if z >= a && z < b { return lerp_rgb(ca, cb, (z - a) / (b - a)) }
    }
    STOPS[STOPS.len() - 1].1
}

/// The viewport as one of the client's distance bands draws it: summaries
/// of radius `r`, each the height the summary rule selects from tiles read
/// through the whole stack, on the elevation ramp, and blue where its
/// parts' wetness, blended across the triangle of parts around a point,
/// crosses half, as the terrain paints it. What
/// the band costs is logged: the first tile, which opens the cells, and
/// then the summaries, each nine tiles.
fn render_summaries(cli: &Cli, w: usize, h: usize, scale: f64, r: u32) -> Vec<u8> {
    use common::summary::{part_offsets, scale as summary_scale, summarize};
    let origin_x = cli.center_x - cli.radius;
    let origin_y = cli.center_y - cli.radius;
    let s = summary_scale(r) as f64;
    // The summary lattice is the tile grid scaled by the summary's width, so
    // the tile conversion at that scale finds a pixel's summary.
    let cell_of = |wx: f64, wy: f64| world::world_to_hex(wx / s, wy / s);
    let mut cells: std::collections::HashSet<(i32, i32)> = std::collections::HashSet::new();
    for py in 0..h {
        for px in 0..w {
            cells.insert(cell_of(origin_x + px as f64 * scale, origin_y + py as f64 * scale));
        }
    }
    let cells: Vec<(i32, i32)> = cells.into_iter().collect();
    let composite = Composite::standard(cli.seed);
    let composite = &composite;

    let t = Instant::now();
    let (sq, sr) = cells[0];
    composite.tile_at(sq * s as i32, sr * s as i32);
    let first = t.elapsed();
    let t = Instant::now();
    let summaries: HashMap<(i32, i32), common::summary::SummaryCell> = cells
        .par_iter()
        .map(|&(sq, sr)| ((sq, sr), summarize(r, sq, sr, composite).expect("the composite has every tile")))
        .collect();
    let took = t.elapsed();
    let wet = summaries.values().filter(|c| c.wet != 0).count();
    let wooded = summaries.values().filter(|c| c.canopy.iter().any(|part| !part.is_empty())).count();
    log::info!(
        "LoD r={r} (summaries {s} tiles wide): {} summaries, {} of them water, {} wooded, from {} samples; first tile {:.0} ms, then {:.2} s wall over every core ({:.0} µs per summary, {:.1} per sample)",
        summaries.len(),
        wet,
        wooded,
        summaries.len() * common::summary::PARTS,
        first.as_secs_f64() * 1e3,
        took.as_secs_f64(),
        took.as_secs_f64() * 1e6 / summaries.len() as f64,
        took.as_secs_f64() * 1e6 / (summaries.len() * common::summary::PARTS) as f64
    );

    let summaries = &summaries;
    // Whether the part at a point of the finer lattice is wet: the summary
    // holding that point as a part says. The tiles' parts are the tiles.
    let step = (s as i32) / 3;
    let part_wet = |fq: i32, fr: i32| -> f64 {
        let wet = part_offsets(r).into_iter().enumerate().any(|(part, (oq, or))| {
            let (pq, pr) = (fq - oq / step, fr - or / step);
            pq.rem_euclid(3) == 0
                && pr.rem_euclid(3) == 0
                && summaries.get(&(pq.div_euclid(3), pr.div_euclid(3))).is_some_and(|c| c.wet & (1 << part) != 0)
        });
        wet as u8 as f64
    };
    // The terrain shader's `wet_between`: the point in axial units of the
    // finer lattice, and the three parts of the triangle it lies in.
    let wet_at = |wx: f64, wy: f64| -> bool {
        if step == 0 {
            return summaries[&cell_of(wx, wy)].wet != 0;
        }
        let rr = wy * 2.0 / 3f64.sqrt();
        let (q, rr) = ((wx - rr / 2.0) / step as f64, rr / step as f64);
        let (bq, br) = (q.floor(), rr.floor());
        let (fx, fy) = (q - bq, rr - br);
        let (bq, br) = (bq as i32, br as i32);
        let wet = if fx + fy < 1.0 {
            part_wet(bq, br) * (1.0 - fx - fy) + part_wet(bq + 1, br) * fx + part_wet(bq, br + 1) * fy
        } else {
            part_wet(bq + 1, br + 1) * (fx + fy - 1.0) + part_wet(bq + 1, br) * (1.0 - fy) + part_wet(bq, br + 1) * (1.0 - fx)
        };
        wet >= 0.5
    };
    let river = cli.courses.then(|| {
        let own = s as i64;
        let at: Vec<(i64, i64)> = cells.iter().map(|&(sq, sr)| (sq as i64, sr as i64)).collect();
        let mut courses: Vec<world::water::Course> = composite.courses(own, &at).into_iter().flatten().filter(|c| c.drawn <= own).collect();
        // A river too wide for the band's level runs along the course of
        // the level that draws it: that level's cells over the view and a
        // ring of them, where a river crossing one leaves the next.
        let mut wide = own * 3;
        while wide <= 729 {
            let mut over: std::collections::HashSet<(i64, i64)> = std::collections::HashSet::new();
            for &(i, j) in &at {
                let (a, b) = world::water::geom::cube_round((i * own) as f64 / wide as f64, (j * own) as f64 / wide as f64);
                over.extend([(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)].map(|(da, db)| (a + da, b + db)));
            }
            let over: Vec<(i64, i64)> = over.into_iter().collect();
            courses.extend(composite.courses(wide, &over).into_iter().flatten().filter(|c| c.drawn == wide));
            wide *= 3;
        }
        let thin = courses.iter().filter(|c| 2.0 * c.beds[0] < scale).count();
        log::info!("Courses: {} of the level's rivers leave a summary in view, {thin} of them narrower than a pixel", courses.len());
        river_cover(&courses, (origin_x, origin_y), w, h, scale)
    });
    let river = &river;
    const WATER: (f64, f64, f64) = (0.35, 0.6, 0.9);
    (0..h)
        .into_par_iter()
        .flat_map(|py| {
            (0..w)
                .flat_map(move |px| {
                    let (wx, wy) = (origin_x + px as f64 * scale, origin_y + py as f64 * scale);
                    let cell = summaries[&cell_of(wx, wy)];
                    let ground = canopy_color(orogen_ramp(cell.z as f64), &cell.canopy);
                    let c = match river {
                        Some(_) if cell.wet & !common::summary::UNDER == (1 << common::summary::PARTS) - 1 => WATER,
                        // The sea is its own plane: a river is drawn to
                        // the shore.
                        Some(cover) if cell.z >= 0 => lerp_rgb(ground, WATER, cover[py * w + px] as f64),
                        Some(_) => ground,
                        None if wet_at(wx, wy) => WATER,
                        None => ground,
                    };
                    [(c.0 * 255.0).min(255.0) as u8, (c.1 * 255.0).min(255.0) as u8, (c.2 * 255.0).min(255.0) as u8]
                })
                .collect::<Vec<u8>>()
        })
        .collect()
}

/// How much of each pixel the rivers cover, from none to all of it: each
/// course a strip its bed's width either side of its line, a pixel's share
/// the part of its width the strip crosses, so a river narrower than a
/// pixel fades and never breaks. `origin` is the first pixel's position and
/// `scale` the world units to a pixel; a tile's position in tiles is a
/// world unit a tile.
fn river_cover(courses: &[world::water::Course], origin: (f64, f64), w: usize, h: usize, scale: f64) -> Vec<f32> {
    /// Straight pieces a curve is drawn in.
    const PIECES: usize = 16;
    let place = |(q, r): (f64, f64)| (q + r * 0.5, r * 3f64.sqrt() / 2.0);
    let mut cover = vec![0f32; w * h];
    let mut strip = |a: (f64, f64), b: (f64, f64), half: f64| {
        let reach = half + scale;
        let px = |x: f64| (((x - origin.0) / scale).floor().max(0.0) as usize).min(w);
        let py = |y: f64| (((y - origin.1) / scale).floor().max(0.0) as usize).min(h);
        let (x0, x1) = (px(a.0.min(b.0) - reach), px(a.0.max(b.0) + reach + scale));
        let (y0, y1) = (py(a.1.min(b.1) - reach), py(a.1.max(b.1) + reach + scale));
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = dx * dx + dy * dy;
        for y in y0..y1 {
            for x in x0..x1 {
                let (wx, wy) = (origin.0 + x as f64 * scale, origin.1 + y as f64 * scale);
                let t = if len2 > 0.0 { (((wx - a.0) * dx + (wy - a.1) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
                let d = (wx - a.0 - t * dx).hypot(wy - a.1 - t * dy);
                let crossed = (d + half).min(scale / 2.0) - (d - half).max(-scale / 2.0);
                let share = (crossed / scale).clamp(0.0, 1.0) as f32;
                let at = &mut cover[y * w + x];
                *at = at.max(share);
            }
        }
    };
    for course in courses {
        let [a, b, c] = course.ends.map(place);
        if let Some(head) = course.head {
            strip(place(head), a, course.beds[0]);
        }
        let mut last = a;
        for k in 1..=PIECES {
            let t = k as f64 / PIECES as f64;
            let (u, v, x) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
            let point = (u * a.0 + v * b.0 + x * c.0, u * a.1 + v * b.1 + x * c.1);
            strip(last, point, course.beds[(k > PIECES / 2) as usize]);
            last = point;
        }
    }
    cover
}

/// How steeply the ground under a pixel climbs along x and y, in z per
/// world unit, read across the pixels either side: at most scales a pixel's
/// neighbouring tile is not in view, and the pixels' are.
fn slope_at(heights: &[f64], w: usize, h: usize, px: usize, py: usize, scale: f64) -> (f64, f64) {
    let at = |x: usize, y: usize| heights[y.min(h - 1) * w + x.min(w - 1)];
    let (x0, x1, y0, y1) = (px.saturating_sub(1), px + 1, py.saturating_sub(1), py + 1);
    let dx = (at(x1, py) - at(x0, py)) / ((x1.min(w - 1) - x0).max(1) as f64 * scale);
    let dy = (at(px, y1) - at(px, y0)) / ((y1.min(h - 1) - y0).max(1) as f64 * scale);
    (dx, dy)
}

/// How lit the ground under a pixel is, from nothing to one, by the light
/// from the north-west at 45°, at true scale, a z being [`world::RISE`] of a
/// tile's spacing.
fn hillshade(heights: &[f64], w: usize, h: usize, px: usize, py: usize, scale: f64) -> f64 {
    let (dx, dy) = slope_at(heights, w, h, px, py, scale);
    let (dx, dy) = (dx * world::RISE, dy * world::RISE);
    // The light points up and towards the top-left of the image.
    let light = (-0.5, -0.5, std::f64::consts::FRAC_1_SQRT_2);
    let n = (-dx, -dy, 1.0);
    let len = (n.0 * n.0 + n.1 * n.1 + 1.0f64).sqrt();
    ((n.0 * light.0 + n.1 * light.1 + n.2 * light.2) / len).clamp(0.0, 1.0)
}

/// One layer's height over the colour beneath it: red where it raises,
/// blue where it cuts, by the square root of its share of `full`, so a
/// shallow cut shows beside the layer's deepest. Nothing where it adds
/// nothing.
fn contribution_color(ground: (f64, f64, f64), delta: f64, full: f64) -> (f64, f64, f64) {
    if delta == 0.0 || full == 0.0 {
        return ground;
    }
    let hue = if delta > 0.0 { (0.85, 0.15, 0.10) } else { (0.10, 0.30, 0.90) };
    lerp_rgb(ground, hue, (delta.abs() / full).sqrt())
}

/// What each layer of the stack has cost so far: each phase's count and the
/// time in the layer's own code, and the cells of the layers beneath that
/// its reads deformed, with the time they took. A layer's cells that no
/// layer pulled were deformed by the tiles themselves.
fn report_cost(composite: &Composite) {
    let m = composite.drain_metrics();
    let ms = |s: &world::events::Spent| s.time.as_secs_f64() * 1e3;
    log::info!("Cost by layer, its own code alone (runs, ms):");
    log::info!("  {:<11} {:>17} {:>17} {:>19}   its reads deformed", "layer", "deform", "prepare", "query");
    for layer in &m.layers {
        let pulled: Vec<String> = layer
            .pulled
            .iter()
            .zip(&m.layers)
            .filter(|(s, _)| s.count > 0)
            .map(|(s, below)| format!("{} {} cells {:.0} ms", below.name, s.count, ms(s)))
            .collect();
        log::info!(
            "  {:<11} {:>7} {:>9.1} {:>7} {:>9.1} {:>9} {:>9.1}   {}",
            layer.name,
            layer.deform.count,
            ms(&layer.deform),
            layer.prepare.count,
            ms(&layer.prepare),
            layer.query.count,
            ms(&layer.query),
            pulled.join(", "),
        );
    }
    let own: f64 = m.layers.iter().map(|l| ms(&l.deform) + ms(&l.prepare) + ms(&l.query)).sum();
    log::info!("  all layers' own code: {own:.0} ms");
}

/// A kind's green: pine blue-green, deciduous green, brush olive.
fn kind_color(kind: common::Content) -> (f64, f64, f64) {
    match kind {
        common::Content::Pine => (0.05, 0.30, 0.22),
        common::Content::Deciduous => (0.16, 0.48, 0.12),
        common::Content::Brush => (0.45, 0.50, 0.18),
        _ => (0.0, 0.0, 0.0),
    }
}

/// Trees over the colour beneath them: the kinds' greens blended by their
/// shares, laid over the ground by the density.
fn trees_color(ground: (f64, f64, f64), kinds: impl Iterator<Item = common::Content>, density: f64) -> (f64, f64, f64) {
    let (mut canopy, mut n) = ((0.0, 0.0, 0.0), 0.0);
    for kind in kinds {
        let c = kind_color(kind);
        canopy = (canopy.0 + c.0, canopy.1 + c.1, canopy.2 + c.2);
        n += 1.0;
    }
    if n == 0.0 {
        return ground;
    }
    lerp_rgb(ground, (canopy.0 / n, canopy.1 / n, canopy.2 / n), 0.35 + 0.65 * density)
}

/// A tile's cover over the colour beneath it, by how many sites it fills.
fn cover_color(ground: (f64, f64, f64), cover: common::Cover) -> (f64, f64, f64) {
    trees_color(ground, cover.filled().map(|(_, s)| s), cover.filled().count() as f64 / common::SITES.len() as f64)
}

/// A stand's density over the colour beneath it, in four bands by its
/// share of a closed stand's: open shows the ground, then thin, half and
/// closed, one green darkening. Bands, not a ramp, so a boundary reads as
/// an edge and the tile hash never shows.
fn stand_color(ground: (f64, f64, f64), density: f64) -> (f64, f64, f64) {
    let share = density / forest::DENSITY_MAX;
    if share < 0.05 {
        ground
    } else if share < 1.0 / 3.0 {
        (0.60, 0.70, 0.35)
    } else if share < 2.0 / 3.0 {
        (0.30, 0.52, 0.20)
    } else {
        (0.08, 0.30, 0.10)
    }
}

/// A summary's canopy over the colour beneath it: its parts' kinds by
/// their shares, laid over by their mean density.
fn canopy_color(ground: (f64, f64, f64), parts: &[common::Canopy]) -> (f64, f64, f64) {
    let kinds = [common::Content::Pine, common::Content::Deciduous, common::Content::Brush];
    let shares = kinds.into_iter().flat_map(|k| parts.iter().flat_map(move |p| std::iter::repeat(k).take(p.share(k) as usize)));
    let density = parts.iter().map(|p| p.density()).sum::<f64>() / parts.len() as f64;
    trees_color(ground, shares, density)
}
