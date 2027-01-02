//! What a player sees of its level: a line under the action bar that fills with its
//! experience, what it earns rising over its own head, and a light about anyone who
//! comes to a level, for all who see them.

use std::{f32::consts::TAU, time::Duration};

use bevy::{asset::RenderAssetUsages, light::NotShadowCaster, mesh::Indices, prelude::*, render::render_resource::PrimitiveTopology};
use common_bevy::{
    components::{ActorAttributes, Experience},
    message::{Do, Event},
    moment::Moment,
    settings::Settings,
};

use crate::{
    components::Viewed,
    plugins::{cel::{Cel, CelMaterial}, horizon::HorizonCells, stone::Stone},
    systems::{help::Describes, struck::float},
};

/// What is earned rises in, and who comes to a level is lit by.
const GOLD: Color = Color::srgb(0.95, 0.78, 0.3);

/// How thick the line is, its ink with it.
const LINE_PX: f32 = 12.0;
/// What of it is filled is drawn in.
const EARNED: Color = Color::srgb_u8(0xe0, 0xb0, 0x64);
/// How large what was earned is written: smaller than what a blow took.
const EARNED_PX: f32 = 22.0;

/// How far the viewed actor has come to its next level.
#[derive(Component)]
pub struct Line;

/// Lays the line under `parent`, as wide as that is. What it stands at is told
/// where help tells of it.
pub fn line(parent: &mut ChildSpawnerCommands) {
    parent.spawn((Line, Describes::default(), Node { height: Val::Px(LINE_PX), ..default() }, Stone::Rail { colour: EARNED, share: 0.0 }));
}

/// `points` as they are written, a mark at each thousand.
fn written(points: u32) -> String {
    let digits = points.to_string();
    digits.chars().enumerate().flat_map(|(at, digit)| (at > 0 && (digits.len() - at) % 3 == 0).then_some(',').into_iter().chain([digit])).collect()
}

/// The experience one of `level` has toward the next, in words, where that is known.
pub fn told(level: u32, experience: Option<&Experience>, settings: &Settings) -> String {
    match experience.and_then(|has| Some((has.0, Experience::needed(level, settings)?))) {
        Some((has, needed)) => format!("{} of {} toward level {}", written(has), written(needed), level + 1),
        None => String::new(),
    }
}

/// Takes the experience the server says the player has, and raises what it earned
/// over its head.
pub fn do_experience(mut commands: Commands, mut reader: MessageReader<Do>, bodies: Query<&Transform>, time: Res<Time>) {
    for message in reader.read() {
        let Event::Experience { ent, experience, earned } = message.event else { continue };
        if let Ok(mut player) = commands.get_entity(ent) {
            player.try_insert(experience);
        }
        if let Some(body) = bodies.get(ent).ok().filter(|_| earned > 0) {
            float(&mut commands, format!("+{}", written(earned)), GOLD, EARNED_PX, body, Moment::ZERO + time.elapsed());
        }
    }
}

/// Fills the line by the viewed actor's experience toward its next level, which is
/// known of the player's own character alone, and has it tell both; it is full at
/// the last.
pub fn update(
    viewed: Query<(&ActorAttributes, Option<&Experience>), With<Viewed>>,
    settings: Res<Settings>,
    line: Single<(&mut Stone, &mut Describes), With<Line>>,
    mut shown: Local<Option<(u32, Option<(u32, Option<u32>)>)>>,
) {
    let Ok((attrs, experience)) = viewed.single() else { return };
    let level = attrs.total_level();
    let stands = (level, experience.map(|experience| (experience.0, Experience::needed(level, &settings))));
    if *shown == Some(stands) {
        return;
    }
    *shown = Some(stands);
    let share = match stands.1 {
        Some((has, Some(needed))) => has as f32 / needed as f32,
        Some((_, None)) => 1.0,
        None => 0.0,
    };
    let (mut stone, mut describes) = line.into_inner();
    *stone = Stone::Rail { colour: EARNED, share: share.min(1.0) };
    describes.0 = format!("Level {level}\n{}", told(level, experience, &settings)).trim_end().to_string();
}

/// The level an actor was last seen at.
#[derive(Component)]
pub struct Seen(u32);

/// How long the light about one who comes to a level lasts, and how tall it comes
/// to stand and how wide it begins, in the world's units.
const LASTS: Duration = Duration::from_millis(1_600);
const TALL: f32 = 4.0;
const WIDE: f32 = 1.1;

/// The light every one who comes to a level stands in.
#[derive(Resource)]
pub struct Light {
    mesh: Handle<Mesh>,
    material: Handle<CelMaterial>,
}

/// A light about `of`, risen since `since` on the client's clock.
#[derive(Component)]
pub struct Rising {
    of: Entity,
    since: Moment,
}

/// A six-sided tube with no ends, a unit to each corner and a unit tall, standing
/// on its origin.
fn tube() -> Mesh {
    let corner = |k: u32| (k as f32 / 6.0 * TAU).sin_cos();
    let positions: Vec<[f32; 3]> = (0..6).flat_map(|k| [0.0, 1.0].map(|y| { let (z, x) = corner(k); [x, y, z] })).collect();
    let normals: Vec<[f32; 3]> = (0..6).flat_map(|k| [(); 2].map(|_| { let (z, x) = corner(k); [x, 0.0, z] })).collect();
    let indices = (0..6u32).flat_map(|k| { let (a, b) = (2 * k, 2 * ((k + 1) % 6)); [a, a + 1, b, b, a + 1, b + 1] }).collect();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_indices(Indices::U32(indices))
}

pub fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<CelMaterial>>, horizon: Res<HorizonCells>) {
    let base = StandardMaterial { base_color: GOLD.darker(0.42), unlit: true, alpha_mode: AlphaMode::Add, cull_mode: None, double_sided: true, ..default() };
    commands.insert_resource(Light { mesh: meshes.add(tube()), material: materials.add(CelMaterial { base, extension: Cel::solid(&horizon) }) });
}

/// Stands a light about each actor whose level has gone up since it was last seen.
pub fn rise(mut commands: Commands, light: Res<Light>, time: Res<Time>, actors: Query<(Entity, &ActorAttributes, &Transform, Option<&Seen>), Changed<ActorAttributes>>) {
    for (of, attrs, body, seen) in &actors {
        let level = attrs.total_level();
        if seen.is_some_and(|seen| level > seen.0) {
            commands.spawn((
                Rising { of, since: Moment::ZERO + time.elapsed() },
                Mesh3d(light.mesh.clone()),
                MeshMaterial3d(light.material.clone()),
                Transform::from_translation(body.translation).with_scale(Vec3::ZERO),
                NotShadowCaster,
            ));
        }
        if seen.is_none_or(|seen| level != seen.0) {
            commands.entity(of).try_insert(Seen(level));
        }
    }
}

/// How wide and how tall the light is a share `gone` of the way through: it shoots
/// up and narrows to nothing.
fn stands(gone: f32) -> Vec2 {
    Vec2::new(WIDE * (1.0 - gone), TALL * (1.0 - (1.0 - gone).powi(3)))
}

/// Keeps each light about its actor where that is drawn, and lets it go at its time
/// or with its actor.
pub fn shine(mut commands: Commands, time: Res<Time>, mut lights: Query<(Entity, &Rising, &mut Transform)>, bodies: Query<&Transform, Without<Rising>>) {
    for (light, rising, mut transform) in &mut lights {
        let gone = (Moment::ZERO + time.elapsed()).since(rising.since).as_secs_f32() / LASTS.as_secs_f32();
        let Some(body) = bodies.get(rising.of).ok().filter(|_| gone < 1.0) else {
            commands.entity(light).try_despawn();
            continue;
        };
        let Vec2 { x: wide, y: tall } = stands(gone);
        *transform = Transform { translation: body.translation, rotation: Quat::from_rotation_y(gone), scale: Vec3::new(wide, tall, wide) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_are_marked_at_each_thousand() {
        assert_eq!([0, 950, 1_000, 25_000, 2_138_750].map(written), ["0", "950", "1,000", "25,000", "2,138,750"]);
    }

    #[test]
    fn a_light_rises_and_narrows_to_nothing() {
        let over: Vec<Vec2> = (0..=10).map(|k| stands(k as f32 / 10.0)).collect();
        assert!(over.windows(2).all(|pair| pair[1].x < pair[0].x && pair[1].y > pair[0].y));
        assert_eq!((over[0].y, over[10].x), (0.0, 0.0));
    }

    /// Only a level gained is lit: not an actor as it is met, nor a build placed.
    #[test]
    fn a_light_stands_about_one_whose_level_went_up() {
        let mut app = App::new();
        app.init_resource::<Time>().insert_resource(Light { mesh: default(), material: default() }).add_systems(Update, rise);
        let actor = app.world_mut().spawn((ActorAttributes::default().at_level(3), Transform::default())).id();
        let lit = |app: &mut App| {
            app.update();
            app.world_mut().query::<&Rising>().iter(app.world()).count()
        };
        assert_eq!(lit(&mut app), 0);
        app.world_mut().get_mut::<ActorAttributes>(actor).unwrap().set_changed();
        assert_eq!(lit(&mut app), 0);
        app.world_mut().entity_mut(actor).insert(ActorAttributes::default().at_level(4));
        assert_eq!(lit(&mut app), 1);
    }
}
