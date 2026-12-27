//! World viewer: the world, or a scenario of hubs, rendered to an image,
//! and the world's ground in 3D (`view3d`).
//!
//! The picture draws what the world holds at each tile, read as the game
//! reads it, with the islands' clouds marked over it: their points and
//! the ways the solver laid through them. The world built here is the
//! server's, so same seed, same image. The hubs view is of no world: it
//! draws a scenario of hearths as the game's own rule settles it (`hubs`).

use std::time::Instant;

use clap::Parser;
use common::Content;
use rapid_qoi::{Colors, Qoi};
use rayon::prelude::*;
use world::island::Kind;
use world::World;

mod hubs;
mod view3d;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layer {
    /// The ground: its height on a ramp, lit from the north-west, the sea
    /// by its depth, rivers and lakes blue, and a tile a tree stands on
    /// dark.
    Ground,
    /// The islands' clouds over whatever is drawn beneath: each way a
    /// line, each point a dot, a peak white, a landing yellow, a
    /// crag grey and a spring blue.
    Cloud,
    /// A scenario: `--hearth`'s hearths settled into hubs by the game's
    /// rule, their cores, influence and what took what in, over whatever
    /// is drawn beneath.
    Hubs,
}

/// Every view by its command-line name. The one list: parsing, the help
/// text and the error message all read it.
const LAYERS: &[(&str, Layer)] = &[("ground", Layer::Ground), ("cloud", Layer::Cloud), ("hubs", Layer::Hubs)];

fn layer_names() -> String {
    LAYERS.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")
}

fn layer_help() -> String {
    format!("Comma-separated views drawn bottom to top. Available: {}", layer_names())
}

fn parse_layers(s: &str) -> Vec<Layer> {
    s.split(',')
        .map(|name| {
            let name = name.trim();
            LAYERS.iter().find(|(n, _)| *n == name).map(|(_, l)| *l).unwrap_or_else(|| {
                eprintln!("Unknown layer: {name:?}. Valid: {}", layer_names());
                std::process::exit(1);
            })
        })
        .collect()
}

#[derive(Parser)]
#[command(name = "world-viewer", about = "Render the world to an image")]
struct Cli {
    /// Center x in world coordinates
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    center_x: f64,

    /// Center y in world coordinates
    #[arg(long, default_value_t = 0.0, allow_hyphen_values = true)]
    center_y: f64,

    /// Viewport radius in world units
    #[arg(long, default_value_t = 600.0)]
    radius: f64,

    #[arg(long)]
    output: Option<String>,

    /// Output image format: qoi or png
    #[arg(long, default_value = "qoi")]
    format: String,

    /// World units per pixel
    #[arg(long, default_value_t = 1.0)]
    scale: f64,

    #[arg(long, default_value_t = world::WORLD_SEED)]
    seed: u64,

    #[arg(long, default_value = "ground,cloud", help = layer_help())]
    layers: String,

    /// The tile the view centres on, `<q>,<r>`, or `+<q>,<r>` counted
    /// from the haven's, in place of the world coordinates; the haven
    /// where neither is given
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
}

fn main() {
    // `world-viewer 3d …` is the live view (`view3d`), which brings its own
    // log.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("3d") {
        let rest = std::iter::once(args[0].clone()).chain(args[2..].iter().cloned()).collect();
        return view3d::run(rest);
    }
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let mut cli = Cli::parse();
    let layers = parse_layers(&cli.layers);
    let haven = common_bevy::haven::launch();
    let counted = |spec: &str, what: &str| {
        let (spec, from) = spec.strip_prefix('+').map_or((spec, (0, 0)), |rest| (rest, (haven.q, haven.r)));
        let hearth = hubs::Hearth::parse(spec).unwrap_or_else(|e| {
            eprintln!("--{what}: {e}");
            std::process::exit(1);
        });
        hubs::Hearth { tile: (hearth.tile.0 + from.0, hearth.tile.1 + from.1), ..hearth }
    };
    let centre = cli.centre.as_deref().map(|spec| counted(spec, "centre").tile);
    if let Some((q, r)) = centre.or(Some((haven.q, haven.r)).filter(|_| cli.center_x == 0.0 && cli.center_y == 0.0)) {
        (cli.center_x, cli.center_y) = common::hex_to_world(q, r);
    }
    let hearths: Vec<hubs::Hearth> = cli.hearth.iter().map(|spec| counted(spec, "hearth")).collect();

    let scale = cli.scale.max(0.5);
    let (origin_x, origin_y) = (cli.center_x - cli.radius, cli.center_y - cli.radius);
    let width = (cli.radius * 2.0 / scale) as u32;
    let (w, h) = (width as usize, width as usize);
    log::info!("world-viewer: center=({},{}) radius={} scale={} seed={:#x} layers=[{}] -> {w}x{h}", cli.center_x, cli.center_y, cli.radius, scale, cli.seed, cli.layers);

    let world = World::new(cli.seed);
    let mut buf = vec![0u8; w * h * 3];
    if layers.contains(&Layer::Ground) {
        let lap = Instant::now();
        let read: Vec<(f64, bool, bool)> = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let (q, r) = world::world_to_hex(origin_x + (i % w) as f64 * scale, origin_y + (i / w) as f64 * scale);
                let tile = world.tile(q, r);
                let trees = tile.cover.filled().any(|(_, growth)| growth != Content::Brush);
                (tile.ground.z as f64, tile.water.is_some() && tile.ground.z > 0, trees)
            })
            .collect();
        let heights: Vec<f64> = read.iter().map(|&(z, ..)| z).collect();
        buf.par_chunks_mut(3).enumerate().for_each(|(i, px)| {
            let lit = 0.55 + 0.6 * hillshade(&heights, w, h, i % w, i / w, scale);
            let (r, g, b) = match read[i] {
                (_, true, _) => (0.16, 0.42, 0.86),
                (_, _, true) => (0.11, 0.30, 0.14),
                (z, ..) => ramp(z),
            };
            let lit = if heights[i] < 0.0 { 1.0 } else { lit };
            px.copy_from_slice(&[(r * lit).clamp(0.0, 1.0), (g * lit).clamp(0.0, 1.0), (b * lit).clamp(0.0, 1.0)].map(|c| (c * 255.0) as u8));
        });
        let land = heights.iter().filter(|&&z| z >= 0.0).count();
        log::info!("Ground: {:.2}s; {} of {} pixels land, {} of them under a river or a lake, highest {:.0}", lap.elapsed().as_secs_f64(), land, w * h, read.iter().filter(|r| r.1).count(), heights.iter().cloned().fold(f64::MIN, f64::max));
    }

    if layers.contains(&Layer::Cloud) {
        let mut dot = |x: f64, y: f64, radius: i64, colour: [u8; 3]| {
            let (px, py) = (((x - origin_x) / scale) as i64, ((y - origin_y) / scale) as i64);
            for dy in -radius..=radius {
                for dx in -radius..=radius {
                    let (x, y) = (px + dx, py + dy);
                    if dx * dx + dy * dy <= radius * radius && x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                        buf[(y as usize * w + x as usize) * 3..][..3].copy_from_slice(&colour);
                    }
                }
            }
        };
        // The islands whose ground the picture's corners and middle are.
        let mut cells: Vec<(i32, i32)> = (0..=4)
            .flat_map(|i| (0..=4).map(move |j| (i, j)))
            .filter_map(|(i, j)| {
                let (q, r) = world::world_to_hex(origin_x + cli.radius * i as f64 / 2.0, origin_y + cli.radius * j as f64 / 2.0);
                world.cell_of(q, r)
            })
            .collect();
        cells.sort_unstable();
        cells.dedup();
        for island in cells.iter().filter_map(|&cell| world.island(cell)) {
            let (ox, oy) = common::hex_to_world(island.centre.0, island.centre.1);
            for way in &island.ways {
                for leg in way.windows(2) {
                    let steps = ((leg[1].0 - leg[0].0).hypot(leg[1].1 - leg[0].1) / scale).ceil().max(1.0) as usize;
                    for k in 0..=steps {
                        let t = k as f64 / steps as f64;
                        dot(ox + leg[0].0 + (leg[1].0 - leg[0].0) * t, oy + leg[0].1 + (leg[1].1 - leg[0].1) * t, 0, [70, 50, 30]);
                    }
                }
            }
            // What is flown to, and the line there from where one leaves.
            for &(i, (x, y, _)) in &island.flights {
                let p = &island.points()[i];
                let steps = ((x - p.x).hypot(y - p.y) / scale).ceil().max(1.0) as usize;
                for t in (0..=steps).filter(|k| k / 4 % 2 == 0).map(|k| k as f64 / steps as f64) {
                    dot(ox + p.x + (x - p.x) * t, oy + p.y + (y - p.y) * t, 0, [250, 250, 250]);
                }
            }
            // What a bouncer throws up to, and the bouncer.
            for bouncer in &island.bouncers {
                let [foot, onto] = [bouncer.tile, bouncer.onto].map(|(q, r)| common::hex_to_world(q, r));
                for t in (0..=8).map(|k| k as f64 / 8.0) {
                    dot(foot.0 + (onto.0 - foot.0) * t, foot.1 + (onto.1 - foot.1) * t, 1, [255, 70, 200]);
                }
                dot(foot.0, foot.1, (2.0 / scale).ceil().max(2.0) as i64, [255, 0, 160]);
                let stead = if island.thrown.iter().any(|(_, thrown)| thrown == bouncer) { ", where no way goes" } else { "" };
                log::info!("A bouncer at {:?}, level {}, throws {} levels up to {:?}{stead}", bouncer.tile, bouncer.level, bouncer.levels, bouncer.onto);
            }
            // The chambers in the rock: the most each goes to, and its landing.
            for chamber in island.halls.iter().flat_map(|hall| &hall.chambers) {
                let p = &chamber.landing;
                let steps = (2.0 * std::f64::consts::PI * chamber.wide / scale).ceil() as usize;
                for turn in (0..steps).map(|k| 2.0 * std::f64::consts::PI * k as f64 / steps as f64) {
                    dot(ox + p.x + chamber.wide * turn.cos(), oy + p.y + chamber.wide * turn.sin(), 0, [150, 60, 220]);
                }
                dot(ox + p.x, oy + p.y, (2.0 / scale).ceil().max(2.0) as i64, [150, 60, 220]);
                log::info!("A chamber at {:?}, its floor at level {:.0}, {:.0} tiles wide and {:.0} levels high", island.cloud.tile_at(p.x, p.y), p.z, 2.0 * chamber.wide, chamber.tall);
            }
            for p in island.points() {
                let colour = match p.kind {
                    Kind::Peak => [255, 255, 255],
                    Kind::Landing => [245, 215, 60],
                    Kind::Crag => [120, 120, 125],
                    Kind::Spring => [40, 110, 235],
                };
                dot(ox + p.x, oy + p.y, (3.0 / scale).ceil().max(2.0) as i64, colour);
            }
            log::info!("The island of cell {:?}: {} points, {} ways, {} flights, {} bouncers, {} caverns", island.cell, island.cloud.points.len(), island.ways.len(), island.flights.len(), island.bouncers.len(), island.cloud.caverns.len());
        }
    }

    if layers.contains(&Layer::Hubs) {
        // The scenario settled whole, or a picture for each hearth built
        let from = if cli.steps { 0 } else { hearths.len() };
        for count in from..=hearths.len() {
            let settled = hubs::settle((haven.q, haven.r), &hearths, count);
            let mut pixels = buf.clone();
            hubs::draw(&mut hubs::Canvas { buf: &mut pixels, w, h, origin: (origin_x, origin_y), scale }, &settled);
            log::info!("Hubs with {count} of {} hearths built:", hearths.len());
            hubs::report(&settled);
            if cli.steps {
                save_step(&cli, &pixels, width, width, count);
            } else {
                buf = pixels;
            }
        }
        log::info!("  legend: a hub's ground filled and outlined in its hue; its reach outlined thin; influence a white wash; white dots the homes players live in, grey ones all else that stands, a ringed dot each hub's hearth; gold the haven and the ground it guards");
        if cli.steps {
            return;
        }
    }

    save(&cli, &buf, width, width);
}

/// Saves step `step` of a run of pictures beside where the one picture
/// would go, its number before the extension.
fn save_step(cli: &Cli, buf: &[u8], width: u32, height: u32, step: usize) {
    let ext = if cli.format == "png" { "png" } else { "qoi" };
    let base = cli.output.clone().unwrap_or_else(|| format!("world.{ext}"));
    let (stem, ext) = base.rsplit_once('.').unwrap_or((&base, ext));
    let stepped = Cli { output: Some(format!("{stem}-{step:02}.{ext}")), format: cli.format.clone(), layers: cli.layers.clone(), centre: None, hearth: Vec::new(), ..*cli };
    save(&stepped, buf, width, height);
}

fn save(cli: &Cli, buf: &[u8], width: u32, height: u32) {
    let output = cli.output.clone().unwrap_or_else(|| if cli.format == "png" { "world.png".to_string() } else { "world.qoi".to_string() });
    match cli.format.as_str() {
        "png" => image::save_buffer(&output, buf, width, height, image::ColorType::Rgb8).expect("Failed to save PNG"),
        _ => {
            let encoded = Qoi { width, height, colors: Colors::Rgb }.encode_alloc(buf).expect("QOI encode failed");
            std::fs::write(&output, &encoded).expect("Failed to write QOI");
        }
    }
    log::info!("Saved {output}");
}

fn lerp_rgb(a: (f64, f64, f64), b: (f64, f64, f64), t: f64) -> (f64, f64, f64) {
    let t = t.clamp(0.0, 1.0);
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)
}

/// A height's colour: the sea by its depth, the land from the sand of the
/// shore through green to the pale rock of the heights.
fn ramp(z: f64) -> (f64, f64, f64) {
    const STOPS: [(f64, (f64, f64, f64)); 7] = [
        (-12.0, (0.10, 0.30, 0.62)),
        (-1.0, (0.42, 0.74, 0.84)),
        (1.0, (0.824, 0.784, 0.588)),
        (8.0, (0.314, 0.627, 0.314)),
        (40.0, (0.353, 0.569, 0.267)),
        (80.0, (0.549, 0.490, 0.380)),
        (120.0, (0.90, 0.90, 0.88)),
    ];
    if z <= STOPS[0].0 {
        return STOPS[0].1;
    }
    for pair in STOPS.windows(2) {
        let ((a, ca), (b, cb)) = (pair[0], pair[1]);
        if z < b {
            return lerp_rgb(ca, cb, (z - a) / (b - a));
        }
    }
    STOPS[STOPS.len() - 1].1
}

/// How lit the ground under a pixel is, from nothing to one, by the light
/// from the north-west at 45°, at true scale, a z being [`world::RISE`] of
/// a tile's spacing; its slope read across the pixels either side.
fn hillshade(heights: &[f64], w: usize, h: usize, px: usize, py: usize, scale: f64) -> f64 {
    let at = |x: usize, y: usize| heights[y.min(h - 1) * w + x.min(w - 1)];
    let (x0, x1, y0, y1) = (px.saturating_sub(1), px + 1, py.saturating_sub(1), py + 1);
    let dx = (at(x1, py) - at(x0, py)) / ((x1.min(w - 1) - x0).max(1) as f64 * scale) * world::RISE;
    let dy = (at(px, y1) - at(px, y0)) / ((y1.min(h - 1) - y0).max(1) as f64 * scale) * world::RISE;
    let light = (-0.5, -0.5, std::f64::consts::FRAC_1_SQRT_2);
    ((-dx * light.0 - dy * light.1 + light.2) / (dx * dx + dy * dy + 1.0).sqrt()).clamp(0.0, 1.0)
}
