//! Reading a map: M opens the map in the player's main hand, north up,
//! and M again puts it away. What a map shows comes with the map: the
//! server sends each chunk of every map the player carries drawn down to
//! a page (`common_bevy::picture`), and each chunk the map charts
//! after, so a map opens with nothing asked.
//!
//! The map is read at one scale whatever its reach, through a window on
//! it. The numpad is a compass laid as its keys lie: 8 moves the window
//! north, 6 east, 9 between them, and so round; 5, at its middle, brings
//! the window back to the player, which it follows until it is moved.
//! + and - bring the ground nearer and further, and 0 puts the map away.
//! Each map keeps the window it was last read through while the client
//! runs.
//!
//! A wagon is sent on the map too: its settler, asked to send it, has
//! the map opened to choose where (`Reading::choose`). The hubs it may go
//! to stand out, the one nearest the window's middle is picked, * moves
//! the window to the next of them, and Enter sends the wagon there.
//!
//! The picture is coloured here: the land in its biome's hue, lighter the higher it
//! lies by one scale for them all, with a line at every so many levels, lit from
//! the north-west and darker the more of it is wooded or built on; the sea apart.
//! What is hollow
//! under it is washed over it, darker the deeper it lies, and lined where it
//! ends or passes over another, so of two tunnels that cross the upper one's
//! line runs on. The way
//! between every two hubs the map joins is found here too, from how the
//! map's chunks join (`picture::Atlas`), and inked from where a wagon sent by
//! the map leaves one chunk to where it leaves the next, though not by its steps
//! inside each, in dashes where it goes under rock. A mark stands at each hub, and one where the player is,
//! held at the window's edge while the player is off it. That last is
//! the one thing shown of the world as it is now.

use std::{collections::HashMap, sync::{Arc, LazyLock}};

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task},
};
use common::Biome;
use common_bevy::{
    chunk::ChunkId,
    components::{
        equipment::{Equipment, Item, Slot},
        position::Position,
        Actor,
    },
    message::{Do, Event, Try},
    picture::{chunk_of, Atlas, Frame, Page, Passed},
};

use crate::systems::{
    focus::Panel,
    gathering::KEYCODE_CLOSE,
};

/// The key that opens the map in hand, and puts it away.
pub const KEYCODE_MAP: KeyCode = KeyCode::KeyM;

/// The keys that move the window on the map, in rows as they lie on the
/// numpad, each with the way it moves it: across and down the picture.
/// The one at the middle brings the window back to the player.
const COMPASS: [[(crate::systems::keycap::Cap, IVec2, &str); 3]; 3] = [
    [(cap(KeyCode::Numpad7), IVec2::new(-1, -1), "north-west"), (cap(KeyCode::Numpad8), IVec2::new(0, -1), "north"), (cap(KeyCode::Numpad9), IVec2::new(1, -1), "north-east")],
    [(cap(KeyCode::Numpad4), IVec2::new(-1, 0), "west"), (cap(KEYCODE_HERE), IVec2::ZERO, "where you stand"), (cap(KeyCode::Numpad6), IVec2::new(1, 0), "east")],
    [(cap(KeyCode::Numpad1), IVec2::new(-1, 1), "south-west"), (cap(KeyCode::Numpad2), IVec2::new(0, 1), "south"), (cap(KeyCode::Numpad3), IVec2::new(1, 1), "south-east")],
];
const KEYCODE_HERE: KeyCode = KeyCode::Numpad5;
use crate::systems::keycap::Cap;
/// A cap in the compass table, which the compiler evaluates.
const fn cap(key: KeyCode) -> Cap {
    Cap::of(key)
}
/// The keys that move the window to the next hub a wagon may be sent to,
/// and send it to the one picked.
const KEYCODE_NEXT: KeyCode = KeyCode::NumpadMultiply;
const KEYCODE_SEND: KeyCode = KeyCode::NumpadEnter;
/// The keys that bring the ground nearer and further.
const KEYCODE_NEARER: KeyCode = KeyCode::NumpadAdd;
const KEYCODE_FURTHER: KeyCode = KeyCode::NumpadSubtract;

/// How many tiles the window is across at each scale, and the scale a
/// map opens at.
const SCALES: [f32; 6] = [128., 256., 512., 1024., 2048., 4096.];
const OPENS_AT: usize = 2;
/// How much of the window a press moves it by, and how far from its
/// middle the player may walk before a window that follows is moved.
const MOVED: f32 = 0.25;
const FOLLOWED: f32 = 0.25;

/// The picture's side, in texels and in hundredths of the screen's height.
const SIDE: u32 = 512;
const SIDE_VH: f32 = 70.;

const PAPER: Color = Color::srgb(0.50, 0.44, 0.33);
const HEARTH: Color = Color::srgb(1.0, 0.5, 0.12);
const HERE: Color = Color::srgb(0.85, 0.1, 0.08);
/// A hub a wagon may be sent to, the one picked, and the rim of both.
const OFFERED: Color = Color::srgb(1.0, 0.72, 0.3);
const PICKED: Color = Color::srgb(1.0, 0.95, 0.55);
const RIM: Color = Color::srgb(1.0, 1.0, 1.0);
const EDGE: Color = Color::srgb(0.08, 0.06, 0.04);
const TEXT: Color = Color::srgb(0.85, 0.85, 0.85);

/// The ground's colours, as sRGB: the sea, and what ground wooded or built on is
/// drawn toward.
const SEA: [f32; 3] = [0.52, 0.62, 0.66];
const FULL: [f32; 3] = [0.30, 0.27, 0.18];
/// The hue of each biome's land, in degrees, and how strong it is, by its place in
/// [`Biome::ALL`]: its ground's own, softened to be read on.
const HUES: [[f32; 2]; Biome::ALL.len()] = [[126., 0.080], [112., 0.045], [163., 0.045], [328., 0.045], [93., 0.090], [62., 0.080], [35., 0.016]];
/// How light land is at the sea, and `HIGHEST` levels up or more.
const LIGHT: [f32; 2] = [0.64, 0.90];
const HIGHEST: usize = 240;
/// The colour of each level of each biome's land. How light it is goes by the
/// level alone, or one shade would be two heights on two islands, and rises
/// fastest by the sea, where most ground lies.
static LAND: LazyLock<Vec<[[f32; 3]; HIGHEST + 1]>> = LazyLock::new(|| {
    HUES.iter().map(|&[hue, strength]| std::array::from_fn(|level| {
        let light = LIGHT[0] + (LIGHT[1] - LIGHT[0]) * (level as f32 / HIGHEST as f32).sqrt();
        let Srgba { red, green, blue, .. } = Oklcha::new(light, strength, hue, 1.).into();
        [red, green, blue]
    })).collect()
});
/// What a line of height is drawn toward, how far where it goes alone, how much
/// further for each that goes with it, down a cliff, and the most.
const LINE: [f32; 3] = [0.24, 0.15, 0.08];
const LINE_INK: [f32; 3] = [0.30, 0.15, 0.65];
/// The least ground a line goes round, in tiles: more than a hummock has.
const RINGED: f32 = 600.;
/// What ground hollow under it is drawn toward and how far, just under it and
/// `DEEPEST` levels down or more, and the line a hollow ends in.
const HOLLOW: [f32; 3] = [0.36, 0.34, 0.44];
const DEEP: [f32; 3] = [0.20, 0.20, 0.32];
const DEEPEST: f32 = 60.;
const HOLLOWED: f32 = 0.62;
const HOLLOW_LINE: [u8; 4] = [33, 28, 43, 255];
/// What a bridge is drawn in.
const DECK: [u8; 4] = [104, 72, 40, 255];
/// The ink a way is drawn in, that of its dashes under rock, how many texels
/// wide it is, and how many long a dash and the gap behind it are.
const WAY: [u8; 4] = [122, 28, 20, 255];
const WAY_UNDER: [u8; 4] = [255, 217, 190, 255];
const WAY_TEXELS: i32 = 2;
const DASH: u32 = 5;
const GAP: u32 = 3;
/// How much of the colour of ground wholly wooded or built on is `FULL`, and how much
/// lighter or darker a level's rise or fall toward the light draws it.
const FULLNESS: f32 = 0.55;
const RELIEF: f32 = 0.035;
/// The most levels of rise or fall the light tells apart.
const STEEPEST: i32 = 3;

type Tile = (i32, i32);

/// The maps the player carries, by number, each as the server has sent
/// it.
#[derive(Resource, Default)]
pub struct Maps(HashMap<u32, Arc<Atlas>>);

/// A window on a map: the tile at its middle, its scale, and whether it
/// follows the player. A map not yet read is opened on the player.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Window {
    at: Tile,
    scale: usize,
    follows: bool,
}

impl Default for Window {
    fn default() -> Self {
        Window { at: (0, 0), scale: OPENS_AT, follows: true }
    }
}

/// The map the player reads: whether it is open, the number of the one
/// in hand and the window on it, the window each other map was last read
/// through, and what is chosen while a wagon's way is chosen on it.
#[derive(Resource, Default)]
pub struct Reading {
    open: bool,
    map: Option<u32>,
    window: Window,
    left: HashMap<u32, Window>,
    sending: Option<Sending>,
}

/// A wagon's way being chosen on the map: the settler that speaks of the
/// wagon, the hubs it may go to, and the window to come back to.
#[derive(Clone)]
struct Sending {
    settler: Entity,
    offered: Vec<Tile>,
    before: Window,
}

impl Reading {
    pub fn open(&self) -> bool {
        self.open
    }

    fn frame(&self) -> Frame {
        Frame { centre: self.window.at, across: SCALES[self.window.scale] }
    }

    /// Opens the map to choose which of `offered`, hubs it holds, the
    /// wagon `settler` speaks of is sent to, the window on the first of them. Nothing where none
    /// is offered.
    pub fn choose(&mut self, settler: Entity, offered: Vec<Tile>) {
        let Some(&first) = offered.first() else { return };
        self.sending = Some(Sending { settler, offered, before: self.window });
        self.window = Window { at: first, follows: false, ..self.window };
        self.open = true;
    }

    /// The hub a wagon would be sent to: of those offered, the one
    /// nearest the middle of `frame`.
    fn picked(&self, frame: Frame) -> Option<Tile> {
        let off = |hub: &Tile| (frame.spot(*hub, Vec3::ZERO) - 0.5).length_squared();
        self.sending.as_ref()?.offered.iter().copied().min_by(|a, b| off(a).total_cmp(&off(b)))
    }

    /// Puts the map away: a window moved to choose a wagon's way goes
    /// back where it was.
    fn close(&mut self) {
        self.open = false;
        if let Some(Sending { before, .. }) = self.sending.take() {
            self.window = before;
        }
    }

    /// Takes map `held` in hand: the window on the one it had is kept,
    /// and the one `held` was last read through is before it again.
    fn take(&mut self, held: Option<u32>) {
        if self.sending.is_some() {
            self.close();
        }
        if let Some(was) = self.map {
            self.left.insert(was, self.window);
        }
        self.window = held.and_then(|number| self.left.get(&number).copied()).unwrap_or_default();
        self.map = held;
    }
}

/// Puts the map away as the character that read it is gone.
pub fn part(_: On<crate::plugins::shell::Parted>, mut reading: ResMut<Reading>) {
    reading.close();
}

/// Where the window this player last read each map through is kept between
/// runs.
fn windows_path() -> Option<std::path::PathBuf> {
    user_data::folder("client").map(|folder| folder.join(format!("{}.json", crate::network::named("maps"))))
}

/// Has each map read in an earlier run opened as it was left then.
pub fn recall(mut reading: ResMut<Reading>) {
    let Some(text) = windows_path().and_then(|path| std::fs::read_to_string(path).ok()) else { return };
    match serde_json::from_str::<HashMap<u32, Window>>(&text) {
        // A scale this build has no more reads as the widest it has
        Ok(left) => reading.left = left.into_iter().map(|(map, window)| (map, Window { scale: window.scale.min(SCALES.len() - 1), ..window })).collect(),
        Err(e) => warn!("map: the windows kept cannot be read: {e}"),
    }
}

/// Keeps the window every map was last read through as the map is put
/// away, for the next run. Written beside the file and renamed over it,
/// so a run that stops mid-write leaves the last whole one.
pub fn keep(reading: Res<Reading>, mut was_open: Local<bool>) {
    let closed = *was_open && !reading.open;
    *was_open = reading.open;
    if !closed {
        return;
    }
    let Some(path) = windows_path() else { return };
    let mut windows = reading.left.clone();
    if let Some(map) = reading.map {
        windows.insert(map, reading.window);
    }
    let written = (|| {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let partial = path.with_extension("json.partial");
        std::fs::write(&partial, serde_json::to_string_pretty(&windows).map_err(std::io::Error::other)?)?;
        std::fs::rename(&partial, &path)
    })();
    if let Err(e) = written {
        warn!("map: {}: {e}", path.display());
    }
}

/// A colour of [`HOLLOW`]'s kind as a texel.
fn opaque(colour: [f32; 3]) -> [u8; 4] {
    let [r, g, b] = colour.map(|part| (part.clamp(0., 1.) * 255.) as u8);
    [r, g, b, 255]
}

/// How many levels lie between two lines of height where a texel is `across`
/// tiles wide; none where they would run together.
fn lines_apart(across: f32) -> Option<i32> {
    match across {
        near if near <= 2. => Some(12),
        far if far <= 4. => Some(24),
        _ => None,
    }
}

/// Has each stretch of one step in `steps`, a square's `wide` texels a side, that
/// is of fewer than `least` of them be of the step beside it. One the square's edge
/// cuts stays, whatever more there is of it.
fn levelled(steps: &mut [i32], wide: usize, least: usize) {
    let mut met = vec![false; steps.len()];
    for first in 0..steps.len() {
        if met[first] {
            continue;
        }
        let (step, mut cut, mut stretch, mut next) = (steps[first], false, vec![first], 0);
        met[first] = true;
        while let Some(&k) = stretch.get(next) {
            next += 1;
            cut |= k % wide == 0 || k % wide + 1 == wide || k < wide || k + wide >= steps.len();
            for beside in [k.checked_sub(1), Some(k + 1), k.checked_sub(wide), Some(k + wide)].into_iter().flatten() {
                if beside < steps.len() && (beside / wide == k / wide || beside % wide == k % wide) && !met[beside] && steps[beside] == step {
                    met[beside] = true;
                    stretch.push(beside);
                }
            }
        }
        // Its first texel is its topmost, so the one to the left is another's, and settled
        if !cut && stretch.len() < least {
            let beside = steps[first - 1];
            stretch.into_iter().for_each(|k| steps[k] = beside);
        }
    }
}

/// The ground of `atlas` under `frame` coloured, `side` texels a side,
/// as RGBA rows from the north: clear where nothing is charted, what is
/// hollow washed over it, bridges laid over both, each of `ways` inked over that.
pub fn texels(atlas: &Atlas, ways: &[Vec<Passed>], frame: Frame, side: u32) -> Vec<u8> {
    let (wide, across) = (side as usize, frame.across / side as f32);
    let apart = lines_apart(across);
    // The level of each texel's ground, how full it is and its biome
    let mut ground: Vec<Option<(i32, f32, Biome)>> = Vec::with_capacity(wide * wide);
    // Which two lines of height it lies between
    let mut steps: Vec<i32> = Vec::with_capacity(wide * wide);
    // The highest floor under it, and how far under the ground there
    let mut hollows: Vec<Option<(i32, i32)>> = Vec::with_capacity(wide * wide);
    let mut decks: Vec<usize> = Vec::new();
    let mut last: Option<(ChunkId, Option<&Page>)> = None;
    for k in 0..wide * wide {
        let tile = frame.tile((UVec2::new((k % wide) as u32, (k / wide) as u32).as_vec2() + 0.5) / side as f32);
        let chunk = chunk_of(tile);
        let page = match last {
            Some((held, page)) if held == chunk => page,
            _ => atlas.page(chunk),
        };
        last = Some((chunk, page));
        let here = page.and_then(|page| page.at(chunk, tile).map(|(level, full)| (level, full, page.biome())));
        hollows.push(page.and_then(|page| page.hollow(chunk, tile)).map(|floor| (floor, here.map_or(0, |(level, ..)| level - floor))));
        steps.push(apart.zip(here).map_or(0, |(apart, (level, ..))| level.max(0) / apart));
        ground.push(here);
        if page.is_some_and(|page| page.deck(chunk, tile)) {
            decks.push(k);
        }
    }
    levelled(&mut steps, wide, (RINGED / (across * across)) as usize);
    let beside = |k: usize| [(k % wide > 0).then(|| k - 1), (k % wide + 1 < wide).then(|| k + 1), k.checked_sub(wide), (k + wide < wide * wide).then(|| k + wide)].into_iter().flatten();

    let mut texels = Vec::with_capacity(wide * wide * 4);
    for (k, here) in ground.iter().enumerate() {
        let &Some((level, full, biome)) = here else {
            texels.extend([0; 4]);
            continue;
        };
        let mut colour = if level < 0 { SEA } else { LAND[biome as usize][(level as usize).min(HIGHEST)] };
        // The texel toward the light is the one up and to the left
        let toward = if k % wide > 0 && k > wide { ground[k - wide - 1] } else { None };
        let rise = toward.map_or(0, |(lit, ..)| (level.max(0) - lit.max(0)).clamp(-STEEPEST, STEEPEST));
        // A line is drawn on the upper side of it, and none at the shore
        let crossed = beside(k).filter(|&k| level >= 0 && ground[k].is_some_and(|(beside, ..)| beside >= 0)).map(|beside| steps[k] - steps[beside]).max().unwrap_or(0);
        let ink = if crossed > 0 { (LINE_INK[0] + LINE_INK[1] * (crossed - 1) as f32).min(LINE_INK[2]) } else { 0. };
        for (part, (full_of, line)) in colour.iter_mut().zip(FULL.into_iter().zip(LINE)) {
            *part += rise as f32 * RELIEF;
            *part += (full_of - *part) * FULLNESS * full;
            *part += (line - *part) * ink;
        }
        texels.extend(opaque(colour));
    }
    for (k, (texel, hollow)) in texels.chunks_exact_mut(4).zip(&hollows).enumerate() {
        let &Some((floor, depth)) = hollow else { continue };
        // What lies beside it at its level, or over it: the line between two is the upper one's
        if !beside(k).all(|k| hollows[k].is_some_and(|(beside, _)| beside >= floor - common::grid::HEADROOM)) {
            texel.copy_from_slice(&HOLLOW_LINE);
            continue;
        }
        let paper = PAPER.to_srgba();
        let under: [f32; 3] = if texel[3] == 0 { [paper.red, paper.green, paper.blue] } else { std::array::from_fn(|k| texel[k] as f32 / 255.) };
        let deep = (depth as f32 / DEEPEST).clamp(0., 1.);
        texel.copy_from_slice(&opaque(std::array::from_fn(|k| under[k] + (HOLLOW[k] + (DEEP[k] - HOLLOW[k]) * deep - under[k]) * HOLLOWED)));
    }
    for k in decks {
        texels[4 * k..4 * k + 4].copy_from_slice(&DECK);
    }
    let within = -(side as f32)..2. * side as f32;
    for step in ways.iter().flat_map(|way| way.windows(2)) {
        let (from, to) = (frame.spot(step[0].0, Vec3::ZERO) * side as f32, frame.spot(step[1].0, Vec3::ZERO) * side as f32);
        if ![from.x, from.y, to.x, to.y].iter().all(|part| within.contains(part)) {
            continue;
        }
        let under = step[0].1 && step[1].1;
        let steps = (to - from).abs().max_element().ceil().max(1.) as u32;
        for step in (0..=steps).filter(|step| !under || step % (DASH + GAP) < DASH) {
            let middle = from.lerp(to, step as f32 / steps as f32).floor().as_ivec2();
            for (across, down) in (0..WAY_TEXELS).flat_map(|across| (0..WAY_TEXELS).map(move |down| (middle.x + across, middle.y + down))) {
                if (0..side as i32).contains(&across) && (0..side as i32).contains(&down) {
                    let k = ((down as u32 * side + across as u32) * 4) as usize;
                    texels[k..k + 4].copy_from_slice(if under { &WAY_UNDER } else { &WAY });
                }
            }
        }
    }
    texels
}

/// The number of the map `worn` has in its main hand, which is the one
/// there is to read.
pub fn in_hand(worn: &Equipment) -> Option<u32> {
    worn.worn(Slot::MainHand).and_then(Item::map)
}

/// Opens the map in hand on M and puts it away on M again, on the close
/// key, or when the hand holds none; and moves the window on it.
pub fn request(
    mut keys: crate::systems::help::Keys,
    mut reading: ResMut<Reading>,
    player: Query<(Entity, &Equipment, &Position), With<Actor>>,
    mut writer: MessageWriter<Try>,
) {
    let player = player.single().ok();
    let held = player.and_then(|(_, worn, _)| in_hand(worn));
    let stood = player.map(|(.., position)| (position.tile.q, position.tile.r));
    if reading.map != held {
        reading.take(held);
    }
    if reading.open && held.is_none() {
        reading.close();
    }
    // A window that follows the player moves once it has walked well off its middle
    if let Some(stood) = stood.filter(|_| reading.open && reading.window.follows) {
        if (reading.frame().spot(stood, Vec3::ZERO) - 0.5).abs().max_element() > FOLLOWED {
            reading.window.at = stood;
        }
    }
    if keys.world().pressed(KEYCODE_MAP, "Read the map in your hand, or put it away") {
        match (reading.open, held) {
            (true, _) => reading.close(),
            (false, Some(_)) => reading.open = true,
            (false, None) => info!("chart: no map is in hand to read"),
        }
    }
    if !reading.open {
        return;
    }
    let mut keys = keys.of(Panel::Chart);
    if keys.back("Put the map away") {
        reading.close();
        return;
    }
    if let Some(Sending { settler, offered, .. }) = reading.sending.clone() {
        let picked = reading.picked(reading.frame());
        if keys.pressed(KEYCODE_SEND, "Send the wagon to the hub picked, by this map") {
            if let (Some((ent, ..)), Some(to)) = (player, picked) {
                writer.write(Try { event: Event::Send { ent, settler, to } });
            }
            reading.close();
            return;
        }
        if keys.pressed(KEYCODE_NEXT, "Look at the next hub the wagon may be sent to") {
            let at = picked.and_then(|picked| offered.iter().position(|&hub| hub == picked)).map_or(0, |at| (at + 1) % offered.len());
            (reading.window.at, reading.window.follows) = (offered[at], false);
        }
    }
    for (key, by, way) in COMPASS.into_iter().flatten().map(|(cap, by, way)| (cap.key(), by, way)) {
        if !keys.pressed(key, if key == KEYCODE_HERE { "Look where you stand on the map".to_owned() } else { format!("Look {way} on the map") }) {
            continue;
        }
        if key == KEYCODE_HERE {
            if let Some(stood) = stood {
                (reading.window.at, reading.window.follows) = (stood, true);
            }
        } else {
            reading.window.at = reading.frame().tile(Vec2::splat(0.5) + by.as_vec2() * MOVED);
            reading.window.follows = false;
        }
    }
    if keys.pressed(KEYCODE_NEARER, "Look closer at the map") && reading.window.scale > 0 {
        reading.window.scale -= 1;
    }
    if keys.pressed(KEYCODE_FURTHER, "Look at more of the map") && reading.window.scale + 1 < SCALES.len() {
        reading.window.scale += 1;
    }
}

/// Keeps each map carried as the server says it. A client entering the
/// world holds none: the server sends its maps anew.
pub fn do_charted(mut reader: MessageReader<Do>, mut maps: ResMut<Maps>) {
    for message in reader.read() {
        match &message.event {
            Event::Init { .. } if !maps.0.is_empty() => maps.0.clear(),
            Event::Charted { map, sketches, links, hollows, decks, hubs, .. } => {
                let atlas = Arc::make_mut(maps.0.entry(*map).or_default());
                for (at, &(chunk, sketch)) in sketches.iter().enumerate() {
                    let links = links.iter().filter(|link| link.0 as usize == at).map(|link| link.1).collect();
                    let hollows = hollows.iter().filter(|hollow| hollow.0 as usize == at).map(|hollow| hollow.1).collect();
                    let decks = decks.iter().filter(|deck| deck.0 as usize == at).map(|deck| deck.1).collect();
                    atlas.lay(chunk, Page { sketch, links, hollows, decks });
                }
                atlas.mark(hubs.iter().copied());
            }
            _ => {}
        }
    }
}

/// The picture as it is drawn: the one being made off the main thread,
/// the window the one shown is of, and whether the map or the window has
/// changed since the last was begun.
#[derive(Resource, Default)]
pub struct Drawing {
    task: Option<Task<(Frame, Vec<u8>)>>,
    shown: Option<Frame>,
    stale: bool,
}

/// The panel's root, what shows only while a wagon's way is chosen on it,
/// the node its picture is drawn on, and the mark that stands where the
/// player is.
#[derive(Component)]
pub struct ChartPanel;
#[derive(Component)]
pub struct WhileSending;
#[derive(Component)]
pub struct Drawn;
#[derive(Component)]
pub struct HereMark;

/// A mark `size` px across, centred on `spot` of the picture, rimmed in
/// `rim`.
fn mark(spot: Vec2, size: f32, colour: Color, rim: Color) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(spot.x * 100.),
            top: Val::Percent(spot.y * 100.),
            width: Val::Px(size),
            height: Val::Px(size),
            margin: UiRect { left: Val::Px(-size / 2.), top: Val::Px(-size / 2.), ..default() },
            border: UiRect::all(Val::Px(2.)),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(colour),
        BorderColor::all(rim),
    )
}

/// Shows the panel while a map is open, draws the window on the map in
/// hand again as the map or the window changes, and keeps the marks
/// where the hubs and the player are.
pub fn update(
    mut commands: Commands,
    (reading, maps): (Res<Reading>, Res<Maps>),
    mut drawing: ResMut<Drawing>,
    mut images: ResMut<Assets<Image>>,
    mut roots: Query<&mut Node, (With<ChartPanel>, Without<HereMark>, Without<WhileSending>)>,
    mut sending: Query<&mut Node, (With<WhileSending>, Without<HereMark>)>,
    drawn: Query<Entity, With<Drawn>>,
    player: Query<&Position, With<Actor>>,
    mut here: Query<&mut Node, With<HereMark>>,
    asset_server: Res<AssetServer>,
) {
    if reading.is_changed() {
        let shown = |shows: bool| if shows { Display::Flex } else { Display::None };
        match roots.single_mut() {
            Ok(mut node) => node.display = shown(reading.open),
            Err(_) if reading.open => spawn(&mut commands, &asset_server, shown(reading.sending.is_some())),
            Err(_) => {}
        }
        for mut node in &mut sending {
            node.display = shown(reading.sending.is_some());
        }
    }
    if !reading.open {
        return;
    }
    if reading.is_changed() || maps.is_changed() {
        drawing.stale = true;
    }
    let Ok(node) = drawn.single() else { return };
    let none = Arc::new(Atlas::default());
    let atlas = reading.map.and_then(|number| maps.0.get(&number)).unwrap_or(&none);

    if drawing.stale && drawing.task.is_none() {
        drawing.stale = false;
        let (atlas, frame) = (atlas.clone(), reading.frame());
        drawing.task = Some(AsyncComputeTaskPool::get().spawn(async move { (frame, texels(&atlas, &atlas.ways(), frame, SIDE)) }));
    }
    let mut marks = false;
    if let Some((frame, texels)) = drawing.task.as_mut().and_then(|task| block_on(future::poll_once(task))) {
        drawing.task = None;
        drawing.shown = Some(frame);
        let size = Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: 1 };
        let image = Image::new(size, TextureDimension::D2, texels, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD);
        commands.entity(node).insert(ImageNode::new(images.add(image)));
        marks = true;
    }
    let Some(frame) = drawing.shown else { return };
    let stood = player.single().ok().map(|position| frame.spot((position.tile.q, position.tile.r), position.offset).clamp(Vec2::ZERO, Vec2::ONE));
    if marks {
        commands.entity(node).despawn_related::<Children>().with_children(|marks| {
            let (offered, picked) = (reading.sending.as_ref().map_or(&[][..], |sending| sending.offered.as_slice()), reading.picked(frame));
            for hub in atlas.hubs() {
                let spot = frame.spot(hub, Vec3::ZERO);
                if spot.min_element() < 0. || spot.max_element() > 1. {
                    continue;
                }
                let (size, colour, rim) = match (Some(hub) == picked, offered.contains(&hub)) {
                    (true, _) => (22., PICKED, RIM),
                    (false, true) => (16., OFFERED, RIM),
                    (false, false) => (12., HEARTH, EDGE),
                };
                marks.spawn(mark(spot, size, colour, rim));
            }
            marks.spawn((mark(stood.unwrap_or(Vec2::splat(0.5)), 12., HERE, EDGE), HereMark));
        });
    } else if let (Some(stood), Ok(mut node)) = (stood, here.single_mut()) {
        let (left, top) = (Val::Percent(stood.x * 100.), Val::Percent(stood.y * 100.));
        if node.left != left || node.top != top {
            (node.left, node.top) = (left, top);
        }
    }
}

/// The signs of the player, and of what a thing goes to.
const YOU: &str = "\u{f007}";
const GOES: &str = "\u{f061}";
/// The sign of what is hollow under the ground.
const TUNNEL: &str = "\u{f183d}";

/// Spawns the panel: the picture in the middle of the screen, over it the
/// wagon's sign while its way is chosen (`sending`), and under it what the
/// marks stand for and the keys that work it.
fn spawn(commands: &mut Commands, asset_server: &AssetServer, sending: Display) {
    use crate::systems::{keycap::{hint_row, Hint}, planning::AWAY};
    let font: Handle<Font> = asset_server.load("fonts/IosevkaNerdFont-Regular.ttf");
    let sign = |sign: &str| (Text::new(sign), TextFont { font: font.clone().into(), font_size: FontSize::Px(15.0), ..default() }, TextColor(TEXT));
    let icon = |stem: &str| (ImageNode::new(asset_server.load(format!("icons/{stem}.png"))), Node { width: Val::Px(24.), height: Val::Px(24.), ..default() });
    commands
        .spawn((
            ChartPanel,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.),
                height: Val::Percent(100.),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|root| {
            root.spawn((
                Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(8.), padding: UiRect::all(Val::Px(10.)), border_radius: BorderRadius::all(Val::Px(6.)), ..default() },
                BackgroundColor(Color::srgba(0.05, 0.05, 0.05, 0.95)),
            ))
            .with_children(|panel| {
                panel.spawn((WhileSending, Node { display: sending, align_items: AlignItems::Center, column_gap: Val::Px(8.), ..default() })).with_children(|wagon| {
                    wagon.spawn(icon("wagon"));
                    wagon.spawn(sign(GOES));
                    wagon.spawn(icon("hearth-sandstone"));
                });
                panel.spawn((Drawn, Node { width: Val::Vh(SIDE_VH), height: Val::Vh(SIDE_VH), overflow: Overflow::clip(), ..default() }, BackgroundColor(PAPER)));
                panel.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(8.), ..default() }).with_children(|legend| {
                    let hollow = Color::srgb(HOLLOW[0], HOLLOW[1], HOLLOW[2]);
                    for (colour, round) in [(HERE, true), (HEARTH, true), (Color::srgb_u8(WAY[0], WAY[1], WAY[2]), false), (hollow, false)] {
                        legend.spawn((
                            Node { width: Val::Px(12.), height: Val::Px(12.), border: UiRect::all(Val::Px(2.)), border_radius: if round { BorderRadius::MAX } else { BorderRadius::ZERO }, ..default() },
                            BackgroundColor(colour),
                            BorderColor::all(EDGE),
                        ));
                        let gap = Node { width: Val::Px(26.), height: Val::Px(24.), margin: UiRect::right(Val::Px(10.)), ..default() };
                        legend.spawn(gap).with_children(|stands| {
                            if colour == HERE {
                                stands.spawn(sign(YOU));
                            } else if colour == HEARTH {
                                stands.spawn(icon("hearth-sandstone"));
                            } else if colour == hollow {
                                stands.spawn(sign(TUNNEL));
                            } else {
                                stands.spawn(sign(AWAY));
                            }
                        });
                    }
                });
                // The compass keys as they lie on the numpad, beside what the rest do
                panel.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(16.), ..default() }).with_children(|keys| {
                    keys.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(2.), ..default() }).with_children(|compass| {
                        for row in COMPASS {
                            compass.spawn(Node { column_gap: Val::Px(2.), ..default() }).with_children(|caps| {
                                for (key, ..) in row {
                                    crate::systems::keycap::keycap(caps, key);
                                }
                            });
                        }
                    });
                    keys.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(4.), ..default() }).with_children(|rest| {
                        hint_row(rest, None, &[Hint::key(crate::cap!(KEYCODE_NEARER), "nearer"), Hint::key(crate::cap!(KEYCODE_FURTHER), "further"), Hint::key(crate::cap!(KEYCODE_CLOSE), "close")]);
                        rest.spawn((WhileSending, Node { display: sending, align_items: AlignItems::Center, column_gap: Val::Px(8.), ..default() })).with_children(|wagon| {
                            wagon.spawn(icon("wagon"));
                            hint_row(wagon, None, &[Hint::key(crate::cap!(KEYCODE_NEXT), "next hub"), Hint::key(crate::cap!(KEYCODE_SEND), "send")]);
                        });
                    });
                });
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::{
        chart::{Chart, Leaf, Stand},
        chunk::chunk_tiles,
    };

    /// What a reader holds of `chunks`, every tile of each at `level`
    /// and full or not.
    fn sketched(chunks: &[ChunkId], level: i32, full: bool) -> Atlas {
        lying(chunks, Biome::Meadow, |_| (level, full))
    }

    /// What a reader holds of `chunks` of an island of `biome`, each tile at the
    /// level and as full as `lies` says.
    fn lying(chunks: &[ChunkId], biome: Biome, lies: impl Fn(Tile) -> (i32, bool)) -> Atlas {
        let mut chart = Chart::default();
        for &chunk in chunks {
            chart.lay(Arc::new(Leaf::of(chunk, chunk_tiles(chunk).map(&lies).collect(), Vec::new()).unwrap()));
        }
        read(&chart, biome)
    }

    /// What a reader holds of `chart`, of an island of `biome`.
    fn read(chart: &Chart, biome: Biome) -> Atlas {
        let mut atlas = Atlas::default();
        for leaf in chart.leaves() {
            atlas.lay(leaf.chunk(), Page::of(chart, leaf, biome));
        }
        atlas
    }

    fn bright(texel: [u8; 4]) -> u32 {
        texel[..3].iter().map(|&part| part as u32).sum()
    }

    fn texel(texels: &[u8], frame: Frame, tile: Tile, side: u32) -> [u8; 4] {
        let at = (frame.spot(tile, Vec3::ZERO) * side as f32).as_uvec2();
        let k = ((at.y * side + at.x) * 4) as usize;
        texels[k..k + 4].try_into().unwrap()
    }

    /// The window is coloured where a sketch lies under it and clear
    /// where none does; full ground is darker than open, and the sea is
    /// not the land.
    #[test]
    fn a_window_is_coloured_where_the_map_is_charted() {
        let (side, frame) = (64, Frame { centre: (0, 0), across: 64. });
        let chunks = [ChunkId(0, 0)];
        let off = chunk_tiles(ChunkId(1, 1)).next().unwrap();
        let open = texels(&sketched(&chunks, 4, false), &[], frame, side);
        let land = texel(&open, frame, (0, 0), side);
        assert_eq!((open.len(), land[3]), ((side * side * 4) as usize, 255));
        assert_eq!(texel(&open, frame, off, side), [0; 4]);
        let full = texel(&texels(&sketched(&chunks, 4, true), &[], frame, side), frame, (0, 0), side);
        assert!(full[0] < land[0] && full[1] < land[1]);
        assert_ne!(texel(&texels(&sketched(&chunks, -2, false), &[], frame, side), frame, (0, 0), side), land);
    }

    /// Land is lighter the higher it lies in every biome, and of no two biomes is
    /// it one colour, however high.
    #[test]
    fn land_is_coloured_by_its_biome_and_its_height() {
        let (side, frame) = (16, Frame { centre: (0, 0), across: 16. });
        let land = |biome: Biome, level: i32| texel(&texels(&lying(&[ChunkId(0, 0)], biome, |_| (level, false)), &[], frame, side), frame, (0, 0), side);
        for level in [0, 15, 60, 200] {
            for (k, biome) in Biome::ALL.into_iter().enumerate() {
                assert!(bright(land(biome, level + 30)) > bright(land(biome, level)), "{} at {level}", biome.name());
                assert!(Biome::ALL[..k].iter().all(|&other| land(other, level) != land(biome, level)), "{} at {level}", biome.name());
            }
        }
        assert_eq!(land(Biome::Desert, -3), land(Biome::Marsh, -3), "the sea is one colour");
    }

    /// A hillside is drawn with a line at every so many levels, level ground with
    /// none however high it lies, further out with fewer, and at the widest with
    /// none.
    #[test]
    fn a_line_goes_by_every_so_many_levels() {
        let chunks = common_bevy::chunk::calculate_visible_chunks(ChunkId(0, 0), 5);
        let (hill, level) = (lying(&chunks, Biome::Meadow, |(q, _)| (2 * q + 150, false)), sketched(&chunks, 150, false));
        // How often the row across the middle goes from land into a line, by what is drawn darker than the land to its left
        let lines = |atlas: &Atlas, across: f32| {
            let (side, frame) = (64, Frame { centre: (0, 0), across });
            let row = (side / 2 * side * 4) as usize;
            texels(atlas, &[], frame, side)[row..row + (side * 4) as usize].chunks(4).map(|texel| bright(texel.try_into().unwrap())).collect::<Vec<_>>().windows(2).filter(|pair| pair[1] + 60 < pair[0]).count()
        };
        assert!(lines(&hill, 64.) > 1 && lines(&level, 64.) == 0, "{} up the hill", lines(&hill, 64.));
        assert!(lines_apart(1.) < lines_apart(4.) && lines_apart(8.).is_none());
    }

    /// Ground too small for a line of its own is of the step round it, and so is
    /// what lies in it; larger ground, and what the edge cuts, is as it was.
    #[test]
    fn a_hummock_has_no_line() {
        let wide = 12;
        let lies = |k: usize| match (k % wide, k / wide) { (4, 4) => 3, (3..=5, 3..=5) => 2, (7..=10, 6..=10) => 5, (0, 8) => 4, _ => 1 };
        let mut steps: Vec<i32> = (0..wide * wide).map(lies).collect();
        levelled(&mut steps, wide, 10);
        for (k, step) in steps.into_iter().enumerate() {
            assert_eq!(step, if lies(k) == 2 || lies(k) == 3 { 1 } else { lies(k) }, "{k}");
        }
    }

    /// A way is inked from end to end where it lies in the window, a way
    /// far off it leaves no ink, and the same ground far out in the world
    /// is drawn as it is at the origin.
    #[test]
    fn a_way_is_inked_in_the_window() {
        let (side, frame) = (64, Frame { centre: (0, 0), across: 64. });
        let ground = sketched(&[ChunkId(0, 0)], 0, false);
        let inked = |ways: &[Vec<Passed>]| texels(&ground, ways, frame, side).chunks(4).filter(|texel| *texel == WAY).count();
        assert!(inked(&[vec![((-6, 3), false), ((6, -3), false)]]) >= 12);
        assert_eq!(inked(&[]), 0);
        assert_eq!(inked(&[vec![((5_000, 0), false), ((5_010, 0), false)]]), 0);

        let far = ChunkId(90_000, -40_000);
        let there = Frame { centre: (far.center().q, far.center().r), across: 64. };
        assert_eq!(texels(&sketched(&[far], 0, false), &[], there, side), texels(&ground, &[], frame, side));
    }

    /// A bridge is drawn where its deck lies, however narrow, and a way over it.
    #[test]
    fn a_bridge_is_drawn_over_the_sea() {
        let (side, frame, chunk) = (256, Frame { centre: (0, 0), across: 40. }, ChunkId(0, 0));
        let stand = |z: i32, deck: bool| Stand { z, full: false, road: deck, under: false, deck, drawn: false };
        let over = |(q, r): Tile| (-1..=1).contains(&(r + q / 2)) && q.abs() < 7;
        let stands = chunk_tiles(chunk).enumerate().flat_map(|(at, tile)| [Some((at, stand(-12, false))), over(tile).then(|| (at, stand(5, true)))]).flatten().collect();
        let mut chart = Chart::default();
        chart.lay(Arc::new(Leaf::laid(chunk, stands, Vec::new(), 1).unwrap()));
        let atlas = read(&chart, Biome::Meadow);
        let drawn = texels(&atlas, &[], frame, side);
        for tile in chunk_tiles(chunk) {
            assert_eq!(texel(&drawn, frame, tile, side) == DECK, over(tile), "{tile:?}");
        }
        let crossed = texels(&atlas, &[vec![((-6, 3), false), ((6, -3), false)]], frame, side);
        assert_eq!(texel(&crossed, frame, (0, 0), side), WAY);
    }

    /// What is hollow is drawn darker than the ground over it and darker the
    /// deeper, with a line where it ends and where one floor passes over
    /// another; on a map of it alone it is drawn on bare paper; and a way under
    /// rock is dashed.
    #[test]
    fn what_is_hollow_is_drawn_under_the_ground() {
        let (side, frame, chunk) = (256, Frame { centre: (0, 0), across: 40. }, ChunkId(0, 0));
        // Two floors side by side, the one well under the other
        let floor = |(q, _): Tile| match q { -9..=-1 => Some(60), 0..=9 => Some(20), _ => None };
        let stand = |z: i32, under: bool| Stand { z, full: false, road: false, under, deck: false, drawn: under };
        let stands = |open: bool| chunk_tiles(chunk).enumerate().flat_map(|(at, tile)| open.then(|| (at, stand(70, false))).into_iter().chain(floor(tile).map(|z| (at, stand(z, true))))).collect();
        let drawn = |open: bool, ways: &[Vec<Passed>]| {
            let mut chart = Chart::default();
            chart.lay(Arc::new(Leaf::laid(chunk, stands(open), Vec::new(), 1).unwrap()));
            texels(&read(&chart, Biome::Meadow), ways, frame, side)
        };
        let (whole, bare) = (drawn(true, &[]), texels(&sketched(&[chunk], 70, false), &[], frame, side));
        let (shallow, deep) = ((-6, 3), (6, -3));
        assert!(bright(texel(&bare, frame, shallow, side)) > bright(texel(&whole, frame, shallow, side)));
        assert!(bright(texel(&whole, frame, shallow, side)) > bright(texel(&whole, frame, deep, side)));
        let row = (side / 2 * side * 4) as usize;
        let lines = whole[row..row + (side * 4) as usize].chunks(4).map(|texel| texel == HOLLOW_LINE).collect::<Vec<_>>();
        assert_eq!(lines.windows(2).filter(|pair| !pair[0] && pair[1]).count(), 3, "at either end, and where the one passes under the other");

        assert_eq!(texel(&drawn(false, &[]), frame, shallow, side)[3], 255);
        let inked = |under: bool, ink: [u8; 4]| drawn(true, &[vec![(shallow, under), (deep, under)]]).chunks(4).filter(|texel| *texel == ink).count();
        assert!(inked(true, WAY_UNDER) > 0 && inked(true, WAY_UNDER) < inked(false, WAY));
        assert_eq!((inked(true, WAY), inked(false, WAY_UNDER)), (0, 0));
    }
}
