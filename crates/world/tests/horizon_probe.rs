//! The land's shadows about the haven, as the client draws them from the
//! horizon each place has (`common::horizon`): how long the three levels
//! take over real ground, how much of it stands in shade at a few heights
//! of a morning sun that rises due east, and a picture of each.
//!
//! The picture is a level to a row, the tiles at the top, and a sun to a
//! column, the lowest at the left, north up: ground by its height, shade
//! darkened over it, the sea blue. Written as `proofs/horizon.ppm`.
//!
//! Run: `cargo test --release -p world --test horizon_probe -- --ignored --nocapture`

use std::io::Write;
use std::time::Instant;

use common::grid::RISE;
use common::horizon::{all_due, bearings, horizons, Due, Level, BLOCKS, LEVELS, SIDE};
use common::summary::SummarySource;
use world::events::Composite;
use world::WORLD_SEED;

const HAVEN: (i32, i32) = (107289, -7677);

/// The suns pictured, in degrees above the horizon: the lowest the light
/// is ever cast from, and two higher.
const SUNS: [f32; 3] = [14.0, 22.0, 35.0];

/// A picture's side for one level and sun, in pixels.
const SHOT: usize = 384;

#[test]
#[ignore]
fn horizon_probe() {
    let started = Instant::now();
    let world = Composite::geology(WORLD_SEED, world::water::Params::default());
    println!("progress: reading the haven's ground, which routes its rivers");
    let _ = world.tile_at(HAVEN.0, HAVEN.1);
    println!("progress {:.0}s: routed", started.elapsed().as_secs_f64());

    // The tiles, and each wider level's own cells, as the server sends a
    // client its summaries.
    let ground: [Level; LEVELS] = std::array::from_fn(|k| {
        let scale = 3i32.pow(k as u32);
        let mut level = Level::about(scale, HAVEN);
        for j in 0..SIDE {
            for i in 0..SIDE {
                let (q, r) = level.tile(i, j);
                let height = if scale == 1 { Some(world.ground_at(q, r).height()) } else { world.cell(((scale - 1) / 2) as u32, q / scale, r / scale).map(|(ground, _)| ground.height()) };
                level.heights[j * SIDE + i] = height.map_or(0.0, |height| height.max(0.0) as f32 * RISE);
            }
        }
        println!("progress {:.0}s: level {scale} wide read", started.elapsed().as_secs_f64());
        level
    });
    let top = ground.iter().flat_map(|l| &l.heights).copied().fold(0.0, f32::max);
    println!("highest ground {top:.0} world units; a shadow at {}° runs {:.0}", SUNS[0], top / SUNS[0].to_radians().tan());

    // A sun whose path does not lean: due east all morning.
    let began = Instant::now();
    let mut found = Default::default();
    horizons(&ground, bearings(0.0), SUNS[0].to_radians().tan(), &all_due(), &mut found);
    println!("horizons: {:?} for {} cells", began.elapsed(), LEVELS * SIDE * SIDE);
    let began = Instant::now();
    let tiles: Due = std::array::from_fn(|k| vec![k == 0; BLOCKS * BLOCKS]);
    horizons(&ground, bearings(0.0), SUNS[0].to_radians().tan(), &tiles, &mut Default::default());
    println!("the tiles alone: {:?}", began.elapsed());

    for (k, level) in ground.iter().enumerate() {
        let land = level.heights.iter().filter(|h| **h > 0.0).count().max(1);
        let shares: Vec<String> = SUNS
            .iter()
            .map(|sun| {
                let shaded = (0..SIDE * SIDE).filter(|&c| level.heights[c] > 0.0 && found[k][c][0] > sun.to_radians().tan()).count();
                format!("{sun}°: {:.1}%", 100.0 * shaded as f32 / land as f32)
            })
            .collect();
        println!("level {:2} wide, {:.0} world units across: land in morning shade at {}", level.scale, level.width() * SIDE as f32, shares.join(", "));
    }

    // The picture: each level's square unskewed onto the ground, north up.
    let mut picture = vec![0u8; 3 * SHOT * SUNS.len() * SHOT * LEVELS];
    for (k, level) in ground.iter().enumerate() {
        let across = level.width() * SIDE as f32 * 0.75;
        for (s, sun) in SUNS.iter().enumerate() {
            for py in 0..SHOT {
                for px in 0..SHOT {
                    let (x, z) = ((px as f32 / SHOT as f32 - 0.5) * across, (py as f32 / SHOT as f32 - 0.5) * across);
                    let q = x / 1.5;
                    let r = z / 3f32.sqrt() - 0.5 * q;
                    let (i, j) = ((q / level.scale as f32).round() as i32 + (SIDE / 2) as i32, (r / level.scale as f32).round() as i32 + (SIDE / 2) as i32);
                    let rgb = if i < 0 || j < 0 || i >= SIDE as i32 || j >= SIDE as i32 {
                        [0, 0, 0]
                    } else {
                        let c = j as usize * SIDE + i as usize;
                        let height = level.heights[c];
                        if height <= 0.0 {
                            [40, 70, 120]
                        } else {
                            let tone = 90.0 + 150.0 * (height / top).sqrt();
                            let lit = if found[k][c][0] > sun.to_radians().tan() { 0.35 } else { 1.0 };
                            [(tone * 0.8 * lit) as u8, (tone * lit) as u8, (tone * 0.7 * lit) as u8]
                        }
                    };
                    let at = 3 * ((k * SHOT + py) * SUNS.len() * SHOT + s * SHOT + px);
                    picture[at..at + 3].copy_from_slice(&rgb);
                }
            }
        }
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../proofs/horizon.ppm");
    let mut file = std::fs::File::create(&path).expect("proofs/ is there to write to");
    write!(file, "P6\n{} {}\n255\n", SUNS.len() * SHOT, LEVELS * SHOT).unwrap();
    file.write_all(&picture).unwrap();
    println!("picture: {}", path.display());
}
