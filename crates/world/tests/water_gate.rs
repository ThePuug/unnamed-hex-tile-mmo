//! The water's gate: one network of rivers over the haven's landmass, and
//! the cells every level carves from it.
//!
//! It holds the water to these: **one network**, two stacks each routing
//! for itself giving the same cell at every level, whatever order the
//! cells are asked for in; **water never raises a cell**, none standing
//! higher carved than the ground beneath it; and **every level reads the
//! same rivers**, a cell whose centre stands under a river's water
//! standing under it at the level three times finer too.
//!
//! Run: `cargo test --release -p world --features inspect --test water_gate -- --ignored --nocapture --exact water_gate`

use std::time::Instant;

use world::events::water::{top_bounds, StackGround};
use world::events::Composite;
use world::water::bake::{Rivers, GRAIN};
use world::water::geom::cube_round;
use world::water::Params;
use world::WORLD_SEED;

/// The haven's tile.
const HAVEN: (i32, i32) = (107289, -7677);

#[test]
#[ignore]
fn water_gate() {
    let (one, other) = (Composite::geology(WORLD_SEED, world::water::Params::default()), Composite::geology(WORLD_SEED, world::water::Params::default()));
    let base = Composite::base(WORLD_SEED);
    let mut failures = 0;
    for w in [243i64, 81, 27, 9, 3, 1] {
        let (ci, cj) = cube_round(HAVEN.0 as f64 / w as f64, HAVEN.1 as f64 / w as f64);
        let half = if w == 1 { 96 } else { 48 };
        let cells: Vec<(i64, i64)> = (-half..half).flat_map(|a| (-half..half).map(move |b| (ci + a, cj + b))).collect();
        let t = Instant::now();
        let first: Vec<_> = cells.iter().map(|&(i, j)| one.tile_on(w, (i * w) as i32, (j * w) as i32)).collect();
        let carved = t.elapsed().as_secs_f64();
        // The other stack reads them last to first.
        let (mut differ, mut raised, mut wet, mut held, mut dry_below) = (0, 0, 0, 0, 0);
        for (&(i, j), a) in cells.iter().zip(&first).rev() {
            let b = other.tile_on(w, (i * w) as i32, (j * w) as i32);
            differ += usize::from(a.elevation.to_bits() != b.elevation.to_bits() || a.water != b.water || a.wet != b.wet || a.cover != b.cover);
            let Some(parts) = a.wet else { continue };
            held += 1;
            wet += usize::from(a.water.is_some_and(|s| s > 0.0));
            raised += usize::from(a.elevation > (base.tile_at(a.q, a.r).elevation + 0.5).floor());
            if w >= 3 && parts & 1 != 0 {
                dry_below += usize::from(one.tile_on(w / 3, a.q, a.r).water.is_none());
            }
        }
        println!("level {w}: {} cells read in {carved:.2} s, {held} held, {wet} wet; the two stacks differ at {differ}, {raised} raised by water, {dry_below} wet over a dry centre a level finer", cells.len());
        failures += differ + raised + dry_below;
    }
    assert_eq!(failures, 0, "the water does not hold to its gate");
}

/// CPU time this process has spent, user and kernel, in seconds.
#[cfg(windows)]
fn cpu_seconds() -> f64 {
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        lo: u32,
        hi: u32,
    }
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetProcessTimes(h: isize, created: *mut FileTime, exited: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
    }
    let (mut c, mut e, mut k, mut u) = (FileTime::default(), FileTime::default(), FileTime::default(), FileTime::default());
    // SAFETY: the pseudo-handle of the current process and four live out-parameters.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) };
    let s = |t: &FileTime| ((t.hi as u64) << 32 | t.lo as u64) as f64 * 1e-7;
    s(&k) + s(&u)
}

#[cfg(not(windows))]
fn cpu_seconds() -> f64 {
    f64::NAN
}

/// This process's working set now and at its peak, and its private memory
/// at its peak, in bytes.
#[cfg(windows)]
fn memory() -> (usize, usize, usize) {
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        cb: u32,
        faults: u32,
        peak_working: usize,
        working: usize,
        quota: [usize; 4],
        private: usize,
        peak_private: usize,
    }
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(h: isize, counters: *mut Counters, cb: u32) -> i32;
    }
    let mut m = Counters { cb: std::mem::size_of::<Counters>() as u32, ..Default::default() };
    // SAFETY: the pseudo-handle of the current process and a live, sized out-parameter.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m, m.cb) };
    (m.working, m.peak_working, m.peak_private)
}

#[cfg(not(windows))]
fn memory() -> (usize, usize, usize) {
    (0, 0, 0)
}

/// The rivers routed over the haven's landmass alone: what it takes to
/// read the ground and route it, and the memory it holds while it does
/// and after. It stops itself past `WATER_ROOM` GB (16 by default).
///
/// Run: `cargo test --release -p world --test water_gate -- --ignored --nocapture --exact bake_probe`
#[test]
#[ignore]
fn bake_probe() {
    let (hx, hy) = world::hex_to_world(HAVEN.0, HAVEN.1);
    let site = world::continents::land_site(hx, hy, WORLD_SEED).expect("the haven stands on land");
    let bounds = top_bounds(WORLD_SEED, site).expect("a site with land");
    let gb = |bytes: usize| bytes as f64 / (1u64 << 30) as f64;
    let room: f64 = std::env::var("WATER_ROOM").ok().map_or(16.0, |s| s.parse().expect("a count of GB"));
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        let held = memory().0 as f64 / (1u64 << 30) as f64;
        if held > room {
            println!("stopped: {held:.1} GB held, past the {room} GB allowed");
            std::process::exit(3);
        }
    });
    let ground = StackGround::new(WORLD_SEED);
    let (t, cpu) = (Instant::now(), cpu_seconds());
    let rivers = Rivers::new(&ground, bounds, Params::default());
    let (working, peak, _) = memory();
    let b = rivers.baking;
    println!(
        "site {site:?}: {} cells at {GRAIN} tiles; {:.1} s wall, {:.0} s of processor: ground read {:.1} s, routed {:.1} s, rivers drawn {:.1} s; {} river edges, {} flooded vertices; memory {:.1} GB now, {:.1} GB at its most",
        b.cells,
        t.elapsed().as_secs_f64(),
        cpu_seconds() - cpu,
        b.read,
        b.routed,
        b.drawn,
        b.rivers,
        b.flooded,
        gb(working),
        gb(peak)
    );
}

/// What reading a patch of each level round the haven costs through the
/// whole stack, its rivers routed first.
///
/// Run: `cargo test --release -p world --test water_gate -- --ignored --nocapture --exact carve_probe`
#[test]
#[ignore]
fn carve_probe() {
    let world = Composite::geology(WORLD_SEED, world::water::Params::default());
    let t = Instant::now();
    world.tile_at(HAVEN.0, HAVEN.1);
    println!("the first tile, its rivers routed: {:.1} s", t.elapsed().as_secs_f64());
    for w in [1i64, 3, 9, 27, 81, 243] {
        let (ci, cj) = cube_round(HAVEN.0 as f64 / w as f64, HAVEN.1 as f64 / w as f64);
        let cells: Vec<(i64, i64)> = (-64..64).flat_map(|a| (-64..64).map(move |b| (ci + a, cj + b))).collect();
        let t = Instant::now();
        let wet = cells.iter().filter(|&&(i, j)| world.tile_on(w, (i * w) as i32, (j * w) as i32).water.is_some_and(|s| s > 0.0)).count();
        println!("level {w}: {} cells read on one thread in {:.2} s, {:.0} us each; {wet} wet", cells.len(), t.elapsed().as_secs_f64(), t.elapsed().as_secs_f64() * 1e6 / cells.len() as f64);
    }
}

/// The river edges within `BEDS_REACH` tiles (60 by default) of the tile
/// `BEDS_AT="q,r"`, widest first: what each cuts by.
///
/// Run: `BEDS_AT=q,r cargo test --release -p world --test water_gate -- --ignored --nocapture --exact beds_probe`
#[test]
#[ignore]
fn beds_probe() {
    let spec = std::env::var("BEDS_AT").expect("BEDS_AT names the tile");
    let (q, r) = spec.split_once(',').expect("a tile is q,r");
    let at: (i64, i64) = (q.trim().parse().expect("a whole q"), r.trim().parse().expect("a whole r"));
    let reach: i64 = std::env::var("BEDS_REACH").ok().map_or(60, |s| s.parse().expect("a reach"));
    let (x, y) = world::hex_to_world(at.0 as i32, at.1 as i32);
    let site = world::continents::land_site(x, y, WORLD_SEED).expect("the tile stands on land");
    let ground = StackGround::new(WORLD_SEED);
    let rivers = Rivers::new(&ground, top_bounds(WORLD_SEED, site).expect("a site with land"), Params::default());
    let mut beds = rivers.beds(at, reach);
    beds.sort_by(|a, b| b.2.total_cmp(&a.2));
    for (from, floor, bed, fall, erod) in beds.iter().take(24) {
        println!("leaves ({:.0}, {:.0}): floor {floor:.0}, bed {bed:.1}, falls {fall:.4} a tile, rock {erod:.2}", from.0, from.1);
    }
}

/// The tiles within `BEDS_REACH` of `BEDS_AT` that stand under a river's
/// water without being cut for it: how many, and a few of them, each with
/// the ground beneath, its height carved and its water's surface.
///
/// Run: `BEDS_AT=q,r cargo test --release -p world --test water_gate -- --ignored --nocapture --exact perched_probe`
#[test]
#[ignore]
fn perched_probe() {
    let spec = std::env::var("BEDS_AT").expect("BEDS_AT names the tile");
    let (q, r) = spec.split_once(',').expect("a tile is q,r");
    let at: (i32, i32) = (q.trim().parse().expect("a whole q"), r.trim().parse().expect("a whole r"));
    let reach: i32 = std::env::var("BEDS_REACH").ok().map_or(60, |s| s.parse().expect("a reach"));
    let (world, base) = (Composite::geology(WORLD_SEED, world::water::Params::default()), Composite::base(WORLD_SEED));
    let (mut wet, mut uncut, mut shown) = (0, 0, 0);
    for dq in -reach..=reach {
        for dr in -reach..=reach {
            let view = world.tile_at(at.0 + dq, at.1 + dr);
            let Some(surface) = view.water.filter(|&s| s > view.elevation) else { continue };
            wet += 1;
            let ground = base.tile_at(view.q, view.r).elevation;
            // The lowest dry tile beside it: a bank its water stands over.
            let bank = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)]
                .into_iter()
                .map(|(a, b)| world.tile_at(view.q + a, view.r + b))
                .filter(|n| n.water.is_none_or(|s| s <= n.elevation))
                .map(|n| n.elevation)
                .fold(f64::INFINITY, f64::min);
            if bank < surface {
                uncut += 1;
                if shown < 12 && uncut % 11 == 1 {
                    shown += 1;
                    println!("tile ({}, {}): ground beneath {ground:.1}, carved to {:.0}, water at {surface:.0}, the bank beside it at {bank:.0}", view.q, view.r, view.elevation);
                }
            }
        }
    }
    println!("{wet} tiles under water within {reach} of {at:?}; {uncut} of them stand over a bank beside them");
}

/// The tallest falls within `BEDS_REACH` of `BEDS_AT` (the haven by
/// default): each pair of tiles side by side whose water stands furthest
/// apart, with the ground under each, its height carved and its water,
/// and then the river edges nearest the tallest, each with its floor.
///
/// Run: `cargo test --release -p world --test water_gate -- --ignored --nocapture --exact falls_probe`
#[test]
#[ignore]
fn falls_probe() {
    let at: (i32, i32) = std::env::var("BEDS_AT").ok().map_or(HAVEN, |s| {
        let (q, r) = s.split_once(',').expect("a tile is q,r");
        (q.trim().parse().expect("a whole q"), r.trim().parse().expect("a whole r"))
    });
    let reach: i32 = std::env::var("BEDS_REACH").ok().map_or(60, |s| s.parse().expect("a reach"));
    let (world, base) = (Composite::geology(WORLD_SEED, world::water::Params::default()), Composite::base(WORLD_SEED));
    let mut falls = Vec::new();
    for dq in -reach..=reach {
        for dr in -reach..=reach {
            let high = world.tile_at(at.0 + dq, at.1 + dr);
            let Some(top) = high.water else { continue };
            for (a, b) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)] {
                let low = world.tile_at(high.q + a, high.r + b);
                if let Some(foot) = low.water.filter(|&s| top - s >= 3.0) {
                    falls.push((top - foot, (high.q, high.r), (low.q, low.r)));
                }
            }
        }
    }
    falls.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("{} pairs of tiles whose water stands three levels apart or more", falls.len());
    let show = |(q, r): (i32, i32)| {
        let t = world.tile_at(q, r);
        format!("({q}, {r}) ground {:.0}, carved {:.0}, water {:.0}", base.tile_at(q, r).elevation, t.elevation, t.water.unwrap_or(f64::NAN))
    };
    for &(drop, high, low) in falls.iter().take(12) {
        println!("falls {drop:.0}: {} to {}", show(high), show(low));
    }
    let Some(&(_, high, _)) = falls.first() else { return };
    let waters = world.waters().expect("a stack with water");
    let site = waters.site_of(high.0, high.1).expect("the fall stands on land");
    let mut beds = waters.with(site, |l| l.rivers().beds((high.0 as i64, high.1 as i64), 40));
    beds.sort_by(|a, b| b.2.total_cmp(&a.2));
    for (from, floor, bed, fall, erod) in beds.iter().take(16) {
        println!("leaves ({:.0}, {:.0}): floor {floor:.0}, bed {bed:.1}, falls {fall:.4} a tile, rock {erod:.2}, ground there {:.0}", from.0, from.1, base.tile_at(from.0 as i32, from.1 as i32).elevation);
    }
}

/// Why ground within `BEDS_REACH` of `BEDS_AT` (the haven by default)
/// stands bare: its tiles counted by what keeps a tree off each, in the
/// world's stack and in the same stack with no water.
///
/// Run: `cargo test --release -p world --test water_gate -- --ignored --nocapture --exact bare_probe`
#[test]
#[ignore]
fn bare_probe() {
    use common::cover::{Content, SITES};
    use world::events::climate::{temperature, TREELINE};
    use world::events::forest::SOIL_GRADE;
    let at: (i32, i32) = std::env::var("BEDS_AT").ok().map_or(HAVEN, |s| {
        let (q, r) = s.split_once(',').expect("a tile is q,r");
        (q.trim().parse().expect("a whole q"), r.trim().parse().expect("a whole r"))
    });
    let reach: i32 = std::env::var("BEDS_REACH").ok().map_or(60, |s| s.parse().expect("a reach"));
    let (wet, dry) = (Composite::geology(WORLD_SEED, world::water::Params::default()), Composite::stack_alone(WORLD_SEED));
    #[derive(Default, Debug)]
    struct Tally {
        tiles: usize,
        under_water: usize,
        steep: usize,
        cold: usize,
        wooded: usize,
        grade: f64,
        moisture: f64,
    }
    let (mut with, mut without) = (Tally::default(), Tally::default());
    let mut grades = [0usize; 8];
    for dq in (-reach..=reach).step_by(2) {
        for dr in (-reach..=reach).step_by(2) {
            let (q, r) = (at.0 + dq, at.1 + dr);
            for (stack, tally) in [(&wet, &mut with), (&dry, &mut without)] {
                let t = stack.tile_at(q, r);
                let (x, y) = world::hex_to_world(q, r);
                tally.tiles += 1;
                tally.grade += t.grade();
                tally.moisture += t.moisture.unwrap_or(0.0);
                if t.water.is_some() {
                    tally.under_water += 1;
                } else if t.grade() >= SOIL_GRADE {
                    tally.steep += 1;
                } else if temperature(x, y, t.elevation, WORLD_SEED) <= TREELINE {
                    tally.cold += 1;
                }
                tally.wooded += usize::from((0..SITES.len()).any(|k| matches!(t.cover.growth(k), Content::Pine | Content::Deciduous)));
            }
            let g = wet.tile_at(q, r).grade() / SOIL_GRADE;
            grades[((g * 4.0) as usize).min(7)] += 1;
        }
    }
    println!("with water:    {with:?}");
    println!("without water: {without:?}");
    println!("with water, tiles by steepness in quarters of what holds soil ({SOIL_GRADE:.2} a unit): {grades:?}");
}
