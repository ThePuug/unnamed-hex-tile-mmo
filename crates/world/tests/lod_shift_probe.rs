//! How far the drawn ground moves between one level and the next coarser,
//! over windows of the haven's landmass, in z-levels.
//!
//! A level's centres are every third centre of the level below it, so a
//! coarser level draws a shared centre again and drops the six round it.
//! Three distances, each the coarser surface less the finer:
//!
//! - **shared**: at a centre both levels hold, how far their heights
//!   differ. Nothing but the levels' own rules puts this above zero.
//! - **dropped**: at a centre the coarser level dropped, the coarser
//!   surface there, a third of the way from its centre to the next, less
//!   the finer height: what the morph moves a vertex through.
//! - **thinning**: the same with the coarser centres standing where the
//!   finer level has them: what is left of *dropped* were *shared* zero.
//!
//! Heights are as drawn: a tile's ground, the 3-wide summary by the rule
//! the client's map reads it by, a wider one the stack's own cell. The
//! 3-wide level is read by the stack's cell rule as well, as `3c`.
//!
//! Run: `cargo test --release -p world --test lod_shift_probe -- --ignored --nocapture`

use std::sync::Mutex;
use std::time::Instant;

use common::summary::{ground_of, part_offsets, SummarySource, TileSample};
use world::continents;
use world::events::Composite;
use world::{hex_to_world, WORLD_SEED};

const HAVEN: (i32, i32) = (107289, -7677);

/// Coarser centres along a window's side.
const SIDE: i64 = 36;

/// How far apart the windows' middles stand, in tiles, and how many each
/// way from the haven.
const APART: i32 = 5000;
const EACH_WAY: i32 = 3;

/// How many windows are read.
const WINDOWS: usize = 12;

const DIRECTIONS: [(i64, i64); 6] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)];

/// A level as it is drawn: its width, and whether the 3-wide one is read
/// by the stack's cell rule rather than the map's.
#[derive(Clone, Copy, PartialEq)]
struct Level {
    w: i64,
    cell: bool,
}

impl Level {
    fn name(self) -> String {
        format!("{}{}", self.w, if self.cell && self.w == 3 { "c" } else { "" })
    }
}

/// The height the level draws at the tile (q, r), a centre of it; none
/// over the sea or past the landmass's water.
fn drawn(world: &Composite, level: Level, q: i64, r: i64) -> Option<f64> {
    let (w, (q, r)) = (level.w, (q as i32, r as i32));
    if world.tile_on(w, q, r).wet.is_none() {
        return None;
    }
    let height = if w == 1 {
        world.ground_at(q, r).height()
    } else if w == 3 && !level.cell {
        let parts: [TileSample; 9] = part_offsets(1).map(|(dq, dr)| world.sample(q + dq, r + dr).expect("the stack has every tile"));
        ground_of(&parts).0 as f64
    } else {
        world.cell(((w - 1) / 2) as u32, q / w as i32, r / w as i32)?.0.height()
    };
    (height > 0.0).then_some(height)
}

#[derive(Default)]
struct Spread(Vec<f64>);

impl Spread {
    fn line(&mut self, what: &str) -> String {
        let n = self.0.len();
        if n == 0 {
            return format!("  {what:9} none");
        }
        let mean = self.0.iter().sum::<f64>() / n as f64;
        let mut abs: Vec<f64> = self.0.iter().map(|d| d.abs()).collect();
        abs.sort_by(f64::total_cmp);
        let at = |f: f64| abs[((n - 1) as f64 * f) as usize];
        let over = |least: f64| 100.0 * abs.iter().filter(|&&d| d >= least).count() as f64 / n as f64;
        format!(
            "  {what:9} n {n:7}  mean {mean:+7.2}  |mean| {:6.2}  p50 {:6.2}  p90 {:6.2}  p99 {:6.2}  max {:7.2}   >=1: {:5.1}%  >=4: {:5.1}%",
            abs.iter().sum::<f64>() / n as f64,
            at(0.5),
            at(0.9),
            at(0.99),
            abs[n - 1],
            over(1.0),
            over(4.0)
        )
    }
}

#[test]
#[ignore]
fn lod_shift_probe() {
    let started = Instant::now();
    let world = Composite::geology(WORLD_SEED, world::water::Params::default());
    let (hx, hy) = hex_to_world(HAVEN.0, HAVEN.1);
    let site = continents::land_site(hx, hy, WORLD_SEED).expect("the haven stands on land");
    println!("progress: reading the haven's ground, which routes its rivers");
    let _ = world.tile_at(HAVEN.0, HAVEN.1);
    println!("progress {:.0}s: routed", started.elapsed().as_secs_f64());

    // Windows on the haven's landmass, on land, the haven's first.
    let mut middles: Vec<(i32, i32)> = Vec::new();
    let mut ways: Vec<(i32, i32)> = (-EACH_WAY..=EACH_WAY).flat_map(|a| (-EACH_WAY..=EACH_WAY).map(move |b| (a, b))).collect();
    ways.sort_by_key(|&(a, b)| a.abs().max(b.abs()).max((a + b).abs()));
    for (a, b) in ways {
        let (q, r) = (HAVEN.0 + a * APART, HAVEN.1 + b * APART);
        let (wx, wy) = hex_to_world(q, r);
        if continents::land_site(wx, wy, WORLD_SEED) != Some(site) {
            continue;
        }
        let view = world.tile_at(q, r);
        if view.wet.is_some() && view.elevation > 0.0 && middles.len() < WINDOWS {
            middles.push((q, r));
        }
    }
    println!("progress {:.0}s: {} windows, {SIDE} coarser centres a side: {middles:?}", started.elapsed().as_secs_f64(), middles.len());

    let level = |w: i64| Level { w, cell: false };
    let pairs = [
        (level(1), level(3)),
        (level(1), Level { w: 3, cell: true }),
        (level(3), level(9)),
        (Level { w: 3, cell: true }, level(9)),
        (level(9), level(27)),
        (level(27), level(81)),
        (level(81), level(243)),
    ];
    for (fine, coarse) in pairs {
        let (w, big) = (fine.w, coarse.w);
        let all = Mutex::new((Spread::default(), Spread::default(), Spread::default()));
        let t = Instant::now();
        std::thread::scope(|s| {
            for &(mq, mr) in &middles {
                let (world, all) = (&world, &all);
                s.spawn(move || {
                    let (ci, cj) = ((mq as i64).div_euclid(big), (mr as i64).div_euclid(big));
                    let (mut shared, mut dropped, mut thinning) = (Vec::new(), Vec::new(), Vec::new());
                    for i in ci - SIDE / 2..ci + SIDE / 2 {
                        for j in cj - SIDE / 2..cj + SIDE / 2 {
                            let (q, r) = (i * big, j * big);
                            let (Some(here_c), Some(here_f)) = (drawn(world, coarse, q, r), drawn(world, fine, q, r)) else { continue };
                            shared.push(here_c - here_f);
                            for (di, dj) in DIRECTIONS {
                                let (nq, nr) = (q + di * big, r + dj * big);
                                let (Some(next_c), Some(next_f), Some(child)) = (drawn(world, coarse, nq, nr), drawn(world, fine, nq, nr), drawn(world, fine, q + di * w, r + dj * w)) else { continue };
                                dropped.push((2.0 * here_c + next_c) / 3.0 - child);
                                thinning.push((2.0 * here_f + next_f) / 3.0 - child);
                            }
                        }
                    }
                    let mut all = all.lock().unwrap();
                    all.0 .0.extend(shared);
                    all.1 .0.extend(dropped);
                    all.2 .0.extend(thinning);
                });
            }
        });
        let (mut shared, mut dropped, mut thinning) = all.into_inner().unwrap();
        println!("{} -> {} ({:.0} s), coarser less finer, in z-levels:", fine.name(), coarse.name(), t.elapsed().as_secs_f64());
        println!("{}", shared.line("shared"));
        println!("{}", dropped.line("dropped"));
        println!("{}", thinning.line("thinning"));
    }
    println!("done in {:.0} s", started.elapsed().as_secs_f64());
}
