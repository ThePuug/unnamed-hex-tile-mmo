//! The 3D view: the world's ground over an area, drawn by the game's own
//! mesh builders, either as the tiles (`common_bevy::summary_mesh`), so
//! a tile's corners follow the corner rule and a face between tiles out
//! of reach stands as a wall, or as the far ground, one mesh thinned by
//! its distance from the camera (`common_bevy::relief`). The world is
//! read as the game reads it, a tile at a time; the ways are the islands'
//! own.
//!
//! The tiles are built when first shown and kept; the far ground is built
//! again from where the camera stands each time 0 is pressed.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bevy::asset::RenderAssetUsages;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::view::screenshot::{save_to_disk, Screenshot};
use clap::Parser;

use common_bevy::geometry::flat_top_tile_center;
use common_bevy::summary::{mesh_region_lattice, summary_lattice};
use common_bevy::summary_mesh::{build_summary_mesh_region, build_water_mesh_region, MeshRegionKey};
use common_bevy::surface::height_y;
use world::World;

#[derive(Parser)]
#[command(name = "world-viewer 3d", about = "The world's ground in 3D, as tiles or as the far ground")]
struct Cli {
    /// The tile the view is centred on, as q,r: the haven by default, which
    /// `HAVEN=<q>,<r>` moves as it moves the server's.
    #[arg(long, allow_hyphen_values = true)]
    centre: Option<String>,
    /// How far the view reaches either way of its centre, in tiles.
    #[arg(long, default_value_t = 384)]
    radius: i32,
    /// The sea hidden from the start.
    #[arg(long)]
    no_water: bool,
    /// Faces highlighted from the start.
    #[arg(long)]
    faces: bool,
    /// The islands' ways overlaid from the start.
    #[arg(long)]
    lines: bool,
    /// The tile the camera looks at, as q,r: the centre by default.
    #[arg(long, allow_hyphen_values = true)]
    look: Option<String>,
    /// The way the camera looks, in degrees clockwise from north.
    #[arg(long, default_value_t = 90.0)]
    bearing: f32,
    /// How far below the horizon it looks, in degrees.
    #[arg(long, default_value_t = 35.0)]
    pitch: f32,
    /// How far it stands from what it looks at, in world units.
    #[arg(long, default_value_t = 260.0)]
    distance: f32,
    /// The camera looking from the start at the lowest floor under the rock
    /// where one lies, and not at the ground over it.
    #[arg(long)]
    under: bool,
    /// Take the first view to this PNG and exit.
    #[arg(long)]
    shot: Option<PathBuf>,
    /// A tile read into the panel once the first view is up, as a click
    /// on it reads it, as q,r.
    #[arg(long, allow_hyphen_values = true)]
    read: Option<String>,
    #[arg(long, default_value_t = world::WORLD_SEED)]
    seed: u64,
    /// Show the far ground first, where the tiles are shown otherwise:
    /// nothing smaller than this times its distance from the camera is
    /// kept.
    #[arg(long)]
    relief: Option<f32>,
}

fn pair(s: &str) -> (i32, i32) {
    let (a, b) = s.split_once(',').expect("a pair as q,r");
    (a.trim().parse().expect("q"), b.trim().parse().expect("r"))
}

/// How much of its light ground loses where rock shuts the sky out whole.
const ROCK_SHADE: f32 = 0.75;

/// The sea's plane: its colour, and how wide it is
/// drawn, in world units, past any radius shown.
const SEA: Color = Color::srgb(0.2, 0.42, 0.62);
const SEA_WIDE: f32 = 20_000.0;

/// One region's meshes as built, in the region's frame, and how far the
/// rock over each vertex of its ground shuts out the sky.
struct Region {
    offset: Vec3,
    ground: (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<u32>),
    shut: Vec<f32>,
    water: Option<(Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<u32>)>,
}

/// The area as built, as tiles (1) or as the far ground (0): its
/// regions, every tile's height, the ways through it as segments in the
/// view's frame, and how long it took.
struct Built {
    level: i64,
    regions: Vec<Region>,
    heights: HashMap<(i32, i32), i32>,
    lines: Vec<[Vec3; 2]>,
    seconds: f64,
    /// What a build has to say of itself, for the status line.
    note: String,
}

#[derive(Resource)]
struct View {
    centre: (i32, i32),
    radius: i32,
    world: Arc<World>,
    level: i64,
    water: bool,
    faces: bool,
    lines: bool,
    /// Whether the camera looks at the lowest floor of a column, under its
    /// ground.
    under: bool,
    built: HashMap<i64, Built>,
    pending: Option<i64>,
    /// When the asked-for build was asked for, and why, for the timings.
    asked: Option<(Instant, &'static str)>,
    shown: Option<(i64, bool, bool, bool)>,
    inspect: String,
    status: String,
    shot: Option<PathBuf>,
    shot_wait: u32,
    read: Option<(i32, i32)>,
    /// How steeply the thinned ground's tolerance grows with distance.
    slope: f32,
}

#[derive(Resource)]
struct Jobs {
    tx: Sender<Built>,
    rx: Mutex<Receiver<Built>>,
}

#[derive(Resource)]
struct Orbit {
    focus: Vec3,
    bearing: f32,
    pitch: f32,
    distance: f32,
}

#[derive(Component)]
struct Shown;

#[derive(Component)]
struct StatusText;

#[derive(Component)]
struct InspectText;

#[derive(Resource)]
struct Launched(Instant);

pub fn run(args: Vec<String>) {
    let launched = Instant::now();
    let cli = Cli::parse_from(args);
    let haven = common_bevy::haven::launch();
    let centre = cli.centre.as_deref().map_or((haven.q, haven.r), pair);
    let (tx, rx) = channel();
    let look = cli.look.as_deref().map(pair).unwrap_or(centre);
    let (fx, fz) = flat_top_tile_center(look.0 - centre.0, look.1 - centre.1, 1.0);
    let view = View {
        centre,
        radius: cli.radius,
        world: Arc::new(World::new(cli.seed)),
        level: if cli.relief.is_some() { 0 } else { 1 },
        water: !cli.no_water,
        faces: cli.faces,
        lines: cli.lines,
        under: cli.under,
        built: HashMap::new(),
        pending: None,
        asked: Some((launched, "launch")),
        shown: None,
        inspect: String::from("click a tile to read it"),
        status: String::new(),
        shot: cli.shot.clone(),
        shot_wait: 0,
        read: cli.read.as_deref().map(pair),
        slope: cli.relief.unwrap_or(0.002),
    };
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window { title: "world-viewer 3d".into(), resolution: (1600u32, 900u32).into(), ..default() }),
            ..default()
        }))
        .insert_resource(ClearColor(Color::srgb(0.62, 0.74, 0.86)))
        .insert_resource(GlobalAmbientLight { brightness: 150.0, ..default() })
        .insert_resource(view)
        .insert_resource(Jobs { tx, rx: Mutex::new(rx) })
        .insert_resource(Orbit { focus: Vec3::new(fx, 0.0, fz), bearing: cli.bearing, pitch: cli.pitch, distance: cli.distance })
        .insert_resource(Launched(launched))
        .add_systems(Startup, setup)
        .add_systems(Update, (keys, orbit, ask, receive, show, inspect, text, shoot).chain())
        .run();
}

fn setup(mut commands: Commands) {
    commands.spawn((Camera3d::default(), Transform::default()));
    commands.spawn((
        DirectionalLight { illuminance: 6000.0, shadow_maps_enabled: false, ..default() },
        Transform::from_xyz(-400.0, 900.0, -300.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    let style = TextFont { font_size: bevy::text::FontSize::Px(15.0), ..default() };
    commands.spawn((
        Text::new(""),
        style.clone(),
        TextColor(Color::BLACK),
        Node { position_type: PositionType::Absolute, top: Val::Px(8.0), left: Val::Px(10.0), ..default() },
        StatusText,
    ));
    commands.spawn((
        Text::new(""),
        style,
        TextColor(Color::BLACK),
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.75)),
        Node { position_type: PositionType::Absolute, bottom: Val::Px(8.0), left: Val::Px(10.0), padding: UiRect::all(Val::Px(6.0)), ..default() },
        InspectText,
    ));
}

/// The switches: 1 the tiles, 0 the far ground from where the camera
/// stands, X the sea, C faces, L the ways, U the floors under the ground to
/// look at, P a screenshot.
fn keys(input: Res<ButtonInput<KeyCode>>, mut view: ResMut<View>, mut commands: Commands, mut exit: MessageWriter<AppExit>) {
    if input.just_pressed(KeyCode::Digit1) {
        view.level = 1;
    }
    if input.just_pressed(KeyCode::Digit0) {
        view.level = 0;
        view.built.remove(&0);
        view.shown = None;
    }
    if input.just_pressed(KeyCode::KeyX) {
        view.water = !view.water;
    }
    if input.just_pressed(KeyCode::KeyC) {
        view.faces = !view.faces;
    }
    if input.just_pressed(KeyCode::KeyL) {
        view.lines = !view.lines;
    }
    if input.just_pressed(KeyCode::KeyU) {
        view.under = !view.under;
    }
    if input.just_pressed(KeyCode::KeyP) {
        let path = PathBuf::from(format!("proofs/world-viewer/view3d-{}.png", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())));
        info!("screenshot to {}", path.display());
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    }
    if input.just_pressed(KeyCode::Escape) {
        exit.write(AppExit::Success);
    }
}

/// Right drag orbits, middle drag pans, the wheel zooms; WASD pans, Q and E
/// turn.
fn orbit(
    mut orbit: ResMut<Orbit>,
    buttons: Res<ButtonInput<MouseButton>>,
    input: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time>,
    view: Res<View>,
    mut camera: Query<&mut Transform, With<Camera3d>>,
) {
    let d = motion.delta;
    if buttons.pressed(MouseButton::Right) {
        orbit.bearing += d.x * 0.3;
        orbit.pitch = (orbit.pitch + d.y * 0.3).clamp(2.0, 89.0);
    }
    let yaw = orbit.bearing.to_radians();
    // Bearing 0 looks north, toward -z; east is +x.
    let ahead = Vec3::new(yaw.sin(), 0.0, -yaw.cos());
    let right = Vec3::new(yaw.cos(), 0.0, yaw.sin());
    let span = orbit.distance;
    if buttons.pressed(MouseButton::Middle) {
        orbit.focus += (-right * d.x + ahead * d.y) * span * 0.002;
    }
    let step = span * time.delta_secs();
    for (key, dir) in [(KeyCode::KeyW, ahead), (KeyCode::KeyS, -ahead), (KeyCode::KeyD, right), (KeyCode::KeyA, -right)] {
        if input.pressed(key) {
            orbit.focus += dir * step;
        }
    }
    if input.pressed(KeyCode::KeyQ) {
        orbit.bearing -= 60.0 * time.delta_secs();
    }
    if input.pressed(KeyCode::KeyE) {
        orbit.bearing += 60.0 * time.delta_secs();
    }
    if scroll.delta.y != 0.0 {
        orbit.distance = (orbit.distance * (1.0 - scroll.delta.y * 0.1)).clamp(5.0, 20_000.0);
    }
    // The focus rides the ground shown under it.
    if let Some(b) = view.built.get(&view.level) {
        if let Some(z) = height_under(b, view.centre, orbit.focus.xz()) {
            let (q, r) = summary_lattice(0).cell_from(view.centre, orbit.focus.xz());
            let floor = view.under.then(|| view.world.tile(q, r).under.last().map(|(floor, _)| floor.ground.z)).flatten();
            orbit.focus.y = height_y(floor.unwrap_or(z) as f32);
        }
    }
    let pitch = orbit.pitch.to_radians();
    let eye = orbit.focus - ahead * orbit.distance * pitch.cos() + Vec3::Y * orbit.distance * pitch.sin();
    if let Ok(mut t) = camera.single_mut() {
        *t = Transform::from_translation(eye).looking_at(orbit.focus, Vec3::Y);
    }
}

/// The height of the tile under a point of the view's frame.
fn height_under(b: &Built, centre: (i32, i32), xz: Vec2) -> Option<i32> {
    b.heights.get(&summary_lattice(0).cell_from(centre, xz)).copied()
}

/// A build asked for where the shown level has none.
fn ask(mut view: ResMut<View>, jobs: Res<Jobs>, orbit: Res<Orbit>) {
    let want = view.level;
    if view.built.contains_key(&want) || view.pending.is_some() {
        return;
    }
    view.pending = Some(want);
    if view.asked.is_none() {
        view.asked = Some((Instant::now(), "switch"));
    }
    let (world, centre, radius, tx, slope) = (view.world.clone(), view.centre, view.radius, jobs.tx.clone(), view.slope);
    let (yaw, pitch) = (orbit.bearing.to_radians(), orbit.pitch.to_radians());
    let eye = orbit.focus.xz() - Vec2::new(yaw.sin(), -yaw.cos()) * orbit.distance * pitch.cos();
    std::thread::spawn(move || {
        let built = if want == 0 { thinned(&world, centre, radius, eye, slope) } else { build(&world, centre, radius) };
        let _ = tx.send(built);
    });
}

fn receive(mut view: ResMut<View>, jobs: Res<Jobs>, launched: Res<Launched>) {
    let Ok(rx) = jobs.rx.lock() else { return };
    while let Ok(built) = rx.try_recv() {
        let key = built.level;
        if view.pending == Some(key) {
            view.pending = None;
        }
        let line = match view.asked.take() {
            Some((at, why)) => format!(
                "level {}: built in {:.1} s; {} {:.1} s ago (from launch {:.1} s)",
                built.level,
                built.seconds,
                why,
                at.elapsed().as_secs_f64(),
                launched.0.elapsed().as_secs_f64()
            ),
            None => format!("level {}: built in {:.1} s", built.level, built.seconds),
        } + &built.note;
        info!("{line}");
        view.status = line;
        view.built.insert(key, built);
    }
}

/// Everything shown replaced when the level or a switch changes, or a
/// build lands.
fn show(
    mut view: ResMut<View>,
    mut commands: Commands,
    shown: Query<Entity, With<Shown>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let key = (view.level, view.water, view.faces, view.lines);
    let Some(b) = view.built.get(&view.level) else { return };
    if view.shown == Some(key) {
        return;
    }
    for e in &shown {
        commands.entity(e).despawn();
    }
    let ground = materials.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.95, ..default() });
    // The sea is one plane, as the game draws it.
    if view.water {
        let sea = materials.add(StandardMaterial { base_color: SEA, perceptual_roughness: 0.6, ..default() });
        commands.spawn((Mesh3d(meshes.add(Plane3d::default().mesh().size(SEA_WIDE, SEA_WIDE))), MeshMaterial3d(sea), Transform::from_xyz(0.0, height_y(-0.5), 0.0), Shown));
    }
    let water = materials.add(StandardMaterial { base_color: Color::srgba(0.15, 0.4, 0.85, 0.75), alpha_mode: AlphaMode::Blend, ..default() });
    // The ramp spans the heights shown.
    let mut zs: Vec<i32> = b.heights.values().copied().collect();
    zs.sort_unstable();
    let pick = |f: f64| zs.get(((zs.len().max(1) - 1) as f64 * f) as usize).copied().unwrap_or(0);
    let (lo, hi) = (pick(0.02), pick(0.98));
    let span = (height_y(lo as f32), height_y(hi as f32).max(height_y(lo as f32) + 1.0));
    for region in &b.regions {
        let (pos, nor, idx) = &region.ground;
        // Under rock the ground is drawn as dark as the sky is shut out.
        let lit = |i: usize| 1.0 - ROCK_SHADE * region.shut.get(i).copied().unwrap_or(0.0);
        let colors: Vec<[f32; 4]> = pos.iter().zip(nor).enumerate().map(|(i, (p, n))| { let [r, g, b, a] = shade(p[1], *n, view.faces, span); [r * lit(i), g * lit(i), b * lit(i), a] }).collect();
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
        mesh.insert_indices(Indices::U32(idx.clone()));
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(ground.clone()), Transform::from_translation(region.offset), Shown));
        if let Some((pos, nor, idx)) = region.water.as_ref().filter(|_| view.water) {
            let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos.clone());
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor.clone());
            mesh.insert_indices(Indices::U32(idx.clone()));
            commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(water.clone()), Transform::from_translation(region.offset), Shown));
        }
    }
    if view.lines && !b.lines.is_empty() {
        let pos: Vec<[f32; 3]> = b.lines.iter().flat_map(|s| [s[0].to_array(), s[1].to_array()]).collect();
        let mut mesh = Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::default());
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        let line = materials.add(StandardMaterial { base_color: Color::srgb(0.9, 0.1, 0.6), unlit: true, ..default() });
        commands.spawn((Mesh3d(meshes.add(mesh)), MeshMaterial3d(line), Transform::default(), Shown));
    }
    view.shown = Some(key);
}

/// A ground vertex's colour: by its height over the span shown, red on a
/// face where faces are highlighted, grey on a wall otherwise.
fn shade(y: f32, n: [f32; 3], faces: bool, span: (f32, f32)) -> [f32; 4] {
    let wall = n[1].abs() < 0.2;
    if wall {
        return if faces { [0.85, 0.12, 0.1, 1.0] } else { [0.45, 0.43, 0.4, 1.0] };
    }
    let t = ((y - span.0) / (span.1 - span.0)).clamp(0.0, 1.0);
    let (low, high) = ([0.25, 0.42, 0.2], [0.9, 0.85, 0.72]);
    [low[0] + (high[0] - low[0]) * t, low[1] + (high[1] - low[1]) * t, low[2] + (high[2] - low[2]) * t, 1.0]
}

/// The tiles round `centre`: every region whose tiles lie within
/// `radius`, its ground meshed by the game's builder, and the ways of the
/// islands in it.
fn build(world: &World, centre: (i32, i32), radius: i32) -> Built {
    let started = Instant::now();
    let rl = mesh_region_lattice();
    let reach = (radius / (2 * common_bevy::summary::MESH_REGION_RADIUS as i32 + 1)) as u32 + 1;
    let regions: Vec<(i32, i32)> = rl.cells_within_distance(rl.cell_id(centre.0, centre.1), reach);
    let mut tiles: Vec<(i32, i32)> = Vec::new();
    for &region in &regions {
        for c in rl.tiles_in_cell(region) {
            for (dq, dr) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)] {
                tiles.push((c.0 + dq, c.1 + dr));
            }
        }
    }
    tiles.sort_unstable();
    tiles.dedup();
    // The tiles' ground as the game draws it, and what is hollow under it.
    let mut grounds: HashMap<(i32, i32), common::grid::Ground> = HashMap::new();
    let mut hollows: HashMap<(i32, i32), Vec<common::grid::Floor>> = HashMap::new();
    // The rivers and lakes over the tiles: the sea is the one plane.
    let mut waters: HashMap<(i32, i32), common::grid::Water> = HashMap::new();
    for &(q, r) in &tiles {
        let tile = world.tile(q, r);
        grounds.insert((q, r), tile.ground);
        if !tile.under.is_empty() {
            hollows.insert((q, r), tile.under.into_iter().map(|(floor, _)| floor).collect());
        }
        if let Some(water) = tile.water.filter(|_| tile.ground.z > 0) {
            waters.insert((q, r), water);
        }
    }
    let mut built = Vec::new();
    for &(mn, mm) in &regions {
        let key = MeshRegionKey { r: 0, mn, mm };
        let height = |a: i32, b: i32| grounds.get(&(a, b)).copied();
        let hollow = |a: i32, b: i32| hollows.get(&(a, b)).cloned().unwrap_or_default();
        let bends = |a: i32, b: i32| world.bends(a, b);
        let Some(ground) = build_summary_mesh_region(0, key, &height, &bends, Some(&hollow)) else { continue };
        let origin = key.origin();
        let (x, z) = flat_top_tile_center(origin.q - centre.0, origin.r - centre.1, 1.0);
        let wet = |a: i32, b: i32| waters.get(&(a, b)).copied();
        let water = Some(build_water_mesh_region(0, key, &wet, &height, &bends, Some(&hollow))).filter(|m| !m.indices.is_empty());
        built.push(Region {
            offset: Vec3::new(x, 0.0, z),
            ground: (ground.positions, ground.normals, ground.indices),
            shut: ground.shut,
            water: water.map(|m| (m.positions, m.normals, [m.indices, m.fall_indices].concat())),
        });
    }
    let note = format!("\n{} triangles", built.iter().map(|region| region.ground.2.len() / 3).sum::<usize>());
    let heights = grounds.iter().map(|(&tile, ground)| (tile, ground.z)).collect();
    Built { level: 1, regions: built, heights, lines: ways(world, centre, radius), seconds: started.elapsed().as_secs_f64(), note }
}

/// The tiles within `radius` of `centre` as one mesh thinned by its
/// distance from `eye`, a place in the view's frame.
fn thinned(world: &World, centre: (i32, i32), radius: i32, eye: Vec2, slope: f32) -> Built {
    let started = Instant::now();
    let mut tiles: HashMap<(i32, i32), world::Tile> = HashMap::new();
    for q in -radius..=radius {
        for r in (-radius).max(-q - radius)..=radius.min(-q + radius) {
            tiles.insert((centre.0 + q, centre.1 + r), world.tile(centre.0 + q, centre.1 + r));
        }
    }
    let read = started.elapsed().as_secs_f64();
    let ranked = common_bevy::relief::rank(radius, |q, r| {
        let tile = tiles.get(&(centre.0 + q, centre.1 + r))?;
        Some(common_bevy::relief::Column { ground: tile.ground, water: tile.water.map(|water| water.surface), under: tile.under.iter().map(|(floor, _)| *floor).collect() })
    });
    let ranking = started.elapsed().as_secs_f64() - read;
    let relief = ranked.mesh(eye, slope, (0.0, 0.0), &|_, _| common::corner::Bends::default(), &[]);
    let meshing = started.elapsed().as_secs_f64() - read - ranking;
    let heights: HashMap<(i32, i32), i32> = tiles.iter().map(|(&at, tile)| (at, tile.ground.z)).collect();
    let shut = relief.ground.shut.clone();
    let whole = |surface: common_bevy::relief::Surface| (surface.positions, surface.normals, [surface.indices, surface.faces].concat());
    let (ground, water) = (whole(relief.ground), whole(relief.water));
    let note = format!(
        "\n{} tiles read in {read:.1} s; {} regions ranked in {ranking:.2} s; drawn as {} regions, {} triangles of ground and {} of water, in {meshing:.2} s",
        heights.len(),
        ranked.regions(),
        relief.regions,
        ground.2.len() / 3,
        water.2.len() / 3
    );
    let region = Region { offset: Vec3::ZERO, ground, shut, water: Some(water).filter(|water| !water.2.is_empty()) };
    Built { level: 0, regions: vec![region], heights, lines: ways(world, centre, radius), seconds: started.elapsed().as_secs_f64(), note }
}

/// The ways of the islands within the view, each leg a segment a little
/// over the way's own height, the flights, and each bouncer's throw to the
/// tile it is laid for, straight up and then across, in the view's frame.
fn ways(world: &World, centre: (i32, i32), radius: i32) -> Vec<[Vec3; 2]> {
    let mut cells: Vec<(i32, i32)> = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)]
        .into_iter()
        .filter_map(|(dq, dr)| world.cell_of(centre.0 + dq * radius, centre.1 + dr * radius))
        .collect();
    cells.sort_unstable();
    cells.dedup();
    let mut lines = Vec::new();
    for island in cells.into_iter().filter_map(|cell| world.island(cell)) {
        // A way's places are in tiles from the island's seat, as the
        // world lays tiles out; the view's frame is the renderer's.
        let (ox, oy) = common::hex_to_world(island.centre.0 - centre.0, island.centre.1 - centre.1);
        let place = |(x, y, z): (f64, f64, f64)| {
            let r = (oy + y) * 2.0 / 3f64.sqrt();
            let q = ox + x - r / 2.0;
            Vec3::new(1.5 * q as f32, height_y(z as f32) + 0.3, 3f32.sqrt() * (r as f32 + q as f32 / 2.0))
        };
        for way in &island.ways {
            lines.extend(way.windows(2).map(|leg| [place(leg[0]), place(leg[1])]));
        }
        lines.extend(island.flights.iter().map(|&(i, from)| (island.points()[i], from)).map(|(p, from)| [place(from), place((p.x, p.y, p.z))]));
        for bouncer in &island.bouncers {
            let at = |(q, r): (i32, i32), level: i32| {
                let (x, y) = common::hex_to_world(q - island.centre.0, r - island.centre.1);
                place((x, y, level as f64))
            };
            let top = at(bouncer.tile, bouncer.level + bouncer.levels as i32);
            lines.extend([[at(bouncer.tile, bouncer.level), top], [top, at(bouncer.onto, bouncer.level + bouncer.levels as i32 - common::grid::JUMP as i32)]]);
        }
    }
    lines
}

/// A left click reads the tile under the cursor into the panel and the
/// log.
fn inspect(
    buttons: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    camera: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut view: ResMut<View>,
) {
    if !buttons.just_pressed(MouseButton::Left) {
        return;
    }
    let (Ok(window), Ok((camera, at))) = (windows.single(), camera.single()) else { return };
    let Some(cursor) = window.cursor_position() else { return };
    let Ok(ray) = camera.viewport_to_world(at, cursor) else { return };
    let Some(b) = view.built.get(&view.level) else { return };
    let mut hit = None;
    let mut t = 0.0;
    while t < 30_000.0 {
        let p = ray.origin + *ray.direction * t;
        if let Some(z) = height_under(b, view.centre, p.xz()) {
            if p.y <= height_y(z as f32) {
                hit = Some(p);
                break;
            }
        }
        t += 0.25;
    }
    let Some(p) = hit else { return };
    let tile = summary_lattice(0).cell_from(view.centre, p.xz());
    view.inspect = read_tile(&view.world, tile);
    info!("{}", view.inspect);
}

/// What the world holds at a tile: its ground, what is under it, its water
/// and what stands on it, and the island it is the ground of.
fn read_tile(world: &World, (q, r): (i32, i32)) -> String {
    let tile = world.tile(q, r);
    let island = world.cell_of(q, r).map_or("open sea".to_string(), |cell| {
        let what = world::island::character(cell, world.seed());
        let traits = what.lead.zip(what.second).map_or("plain".to_string(), |(lead, second)| format!("{lead:?} and {second:?}"));
        format!("the island of cell ({}, {}), {:?}, {traits}", cell.0, cell.1, what.form)
    });
    let mut out = format!("tile ({q}, {r}) on {island}\n  ground {} ({:+.2}){}{}\n", tile.ground.z, tile.ground.fine as f64 / common::grid::Ground::FINE, if tile.road { ", a way" } else { "" }, tile.rock.map_or(String::new(), |rock| format!(", {rock:?}")));
    let wet = |water: common::grid::Water| {
        let runs = water.way().map_or("still".to_string(), |(x, z)| format!("running {:.0} degrees from north", x.atan2(-z).to_degrees().rem_euclid(360.0)));
        format!("water at {} ({:+.2}), {runs}", water.surface.z, water.surface.fine as f64 / common::grid::Ground::FINE)
    };
    for (floor, _) in &tile.under {
        out.push_str(&format!("  under it a floor at {}, rock from {}{}\n", floor.ground.z, floor.roof.z, floor.water.map_or(String::new(), |water| format!(", {}", wet(water)))));
    }
    if let Some(water) = tile.water {
        out.push_str(&format!("  {}\n", wet(water)));
    }
    if !tile.cover.is_empty() {
        out.push_str(&format!("  cover {:?}\n", tile.cover));
    }
    out
}

fn text(view: Res<View>, mut status: Query<&mut Text, (With<StatusText>, Without<InspectText>)>, mut panel: Query<&mut Text, (With<InspectText>, Without<StatusText>)>) {
    let on = |b: bool| if b { "on" } else { "off" };
    let building = view.pending.map_or(String::new(), |w| format!("  building level {w} ..."));
    let line = format!("{} (1 tiles, 0 far)  sea {} (X)  faces {} (C)  ways {} (L)  shot P\n{}{}", if view.level == 0 { "far ground" } else { "tiles" }, on(view.water), on(view.faces), on(view.lines), view.status, building);
    if let Ok(mut t) = status.single_mut() {
        **t = line;
    }
    if let Ok(mut t) = panel.single_mut() {
        **t = view.inspect.clone();
    }
}

/// How many frames a view is shown before `--shot` takes it: a wide
/// area's meshes reach the screen some frames after they are spawned.
const SHOT_AFTER: u32 = 240;

/// With `--shot`, the first view taken once it has drawn [`SHOT_AFTER`]
/// frames, and the viewer closed.
fn shoot(mut view: ResMut<View>, mut commands: Commands, mut exit: MessageWriter<AppExit>) {
    if view.shown.is_some() {
        if let Some(tile) = view.read.take() {
            view.inspect = read_tile(&view.world, tile);
            info!("{}", view.inspect);
        }
    }
    let Some(path) = view.shot.clone() else { return };
    if view.shown.is_none() {
        return;
    }
    view.shot_wait += 1;
    if view.shot_wait == SHOT_AFTER {
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    }
    if view.shot_wait == SHOT_AFTER + 60 {
        exit.write(AppExit::Success);
    }
}
