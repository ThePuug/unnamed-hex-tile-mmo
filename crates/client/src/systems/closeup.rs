//! The closeup: the player as the world draws it, dressed as the server
//! says, idling on a stage of its own, drawn into the equipment tab and
//! onto the character screen.
//!
//! The stage is a second scene of the player's model on a render layer of
//! its own, far under the world, with its own light and a camera drawing
//! into a texture every `CloseupView` shows. The figure stands there
//! from the moment the server says what the character wears and how it
//! looks (`Event::Wearing`), never before, and carries the player's
//! Equipment and Look while there is a player, so the one pipeline that
//! dresses and draws an actor does it. While a look is being chosen
//! (`shell::creator`) it is that look, bare.

use bevy::{
    camera::{visibility::RenderLayers, ClearColorConfig, RenderTarget},
    prelude::*,
    render::render_resource::TextureFormat,
};
use std::f32::consts::PI;

use common_bevy::{
    components::{entity_type::EntityType, equipment::Equipment, look::{Look, People}, name::CharacterName, Actor},
    message::{Do, Event},
    resources::map::Map,
};

use crate::{
    plugins::shell::{creator::Creator, Stage},
    systems::{
        actor, animator,
        character_panel::{CharacterPanelState, PanelTab},
        equipment_panel::CloseupView,
        focus::Panel,
    },
};

/// The stage's layer, seen by its own camera and lit by its own light.
const LAYER: usize = 1;
/// Where the stage stands: far under the world, out of every view.
const STAGE: Vec3 = Vec3::new(0.0, -2000.0, 0.0);
/// The texture's size, twice the view's so the figure stays crisp.
const WIDTH: u32 = 560;
const HEIGHT: u32 = 720;
/// The figure's height in its own units, which the frame is fitted to.
const FIGURE_HEIGHT: f32 = 2.0;
/// One turn of the closeup on a press: a sixth of the way round, so a few
/// show every side.
const TURN: f32 = PI / 3.0;
const TURN_SPEED: f32 = 12.0;
const FOV: f32 = 25.0 * PI / 180.0;
/// How fast the camera moves from one frame of the figure to another.
const FRAME_SPEED: f32 = 9.0;

/// What of the figure the camera frames, in the figure's own units: how
/// much of its height, and the middle of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    height: f32,
    middle: f32,
}

impl Frame {
    /// The whole of it, with room over it for the tallest helm.
    pub const BODY: Frame = Frame { height: 1.2 * FIGURE_HEIGHT, middle: 0.58 * FIGURE_HEIGHT };
    /// Its head and shoulders.
    pub const HEAD: Frame = Frame { height: 0.55 * FIGURE_HEIGHT, middle: 0.76 * FIGURE_HEIGHT };

    /// Where the camera stands to hold it, `r` world units to one of the
    /// figure's. Its front faces -z, so the camera stands there, looking
    /// back at it.
    fn seen(self, r: f32) -> Transform {
        let distance = 0.6 * self.height * r / (FOV / 2.0).tan();
        let at = STAGE + Vec3::Y * self.middle * r;
        Transform::from_translation(at + Vec3::new(0.0, 0.02 * FIGURE_HEIGHT * r, -distance)).looking_at(at, Vec3::Y)
    }
}

/// The character as the server last said it is: what it wears, and how it
/// looks and is called, none where its player has yet to choose. None until
/// the server has said.
#[derive(Default, Resource)]
pub struct Said(pub Option<(Equipment, Option<Look>, Option<CharacterName>)>);

/// The stage's figure: a copy of the player's model.
#[derive(Component)]
pub struct Figure;

#[derive(Component)]
pub struct CloseupCamera;

/// The figure's facing: the stop it turns toward and where it is.
#[derive(Default, Resource)]
pub struct Turn {
    target: f32,
    current: f32,
}

/// The texture the stage's camera draws into.
#[derive(Resource)]
pub struct Closeup(Handle<Image>);

/// Builds the stage: its camera and light.
pub fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    map: Res<Map>,
) {
    let target = images.add(Image::new_target_texture(WIDTH, HEIGHT, TextureFormat::Rgba8UnormSrgb, None));
    commands.insert_resource(Closeup(target.clone()));

    let r = map.radius();
    let at = STAGE + Vec3::Y * Frame::BODY.middle * r;
    commands.spawn((
        CloseupCamera,
        crate::resources::OffWorld,
        Camera3d::default(),
        Camera {
            order: -1,
            // What is behind the figure is whatever the closeup is shown on
            clear_color: ClearColorConfig::Custom(Color::NONE),
            is_active: false,
            ..default()
        },
        RenderTarget::from(target),
        Projection::from(PerspectiveProjection { fov: FOV, near: 0.1, far: 100.0 * r, ..default() }),
        Frame::BODY.seen(r),
        RenderLayers::layer(LAYER),
        // The figure wears the world's look.
        bevy::core_pipeline::prepass::DepthPrepass,
        crate::plugins::ink::Ink::default(),
        crate::systems::camera::grade(),
    ));
    commands.spawn((
        crate::resources::OffWorld,
        DirectionalLight { illuminance: 6000.0, shadow_maps_enabled: false, ..default() },
        // From before the figure and a little over it: a stepped light from
        // the side cuts a face of many facets into shards of shadow
        Transform::from_translation(STAGE + Vec3::new(-1.6, 3.6, -5.0) * r).looking_at(at, Vec3::Y),
        RenderLayers::layer(LAYER),
    ));
}

/// Gives every view of the closeup the texture the stage is drawn into.
pub fn show(mut commands: Commands, closeup: Res<Closeup>, views: Query<Entity, Added<CloseupView>>) {
    for view in &views {
        commands.entity(view).insert(ImageNode::new(closeup.0.clone()));
    }
}

/// Whether the closeup is on screen: the equipment tab shows it in the
/// world, the character screen outside it.
fn on_screen(panel: &CharacterPanelState, stage: Stage) -> bool {
    match stage {
        Stage::CharacterSelect => true,
        Stage::Playing => panel.visible && panel.tab == PanelTab::Equipment,
        _ => false,
    }
}

/// Takes what the server says of the character, out of the world and in
/// it.
pub fn hear(
    mut reader: MessageReader<Do>,
    player: Query<(&Equipment, &Look, Option<&CharacterName>), (With<Actor>, Or<(Changed<Equipment>, Changed<Look>, Changed<CharacterName>)>)>,
    mut said: ResMut<Said>,
) {
    for Do { event } in reader.read() {
        if let Event::Wearing { equipment, look, name } = event {
            said.0 = Some((*equipment, *look, *name));
        }
    }
    if let Ok((equipment, look, name)) = player.single() {
        said.0 = Some((*equipment, Some(*look), name.copied()));
    }
}

/// Keeps the figure on the stage as the character is, or as the look
/// being chosen for it would have it, and stands another in its place
/// where that is of another people, whose body is its own.
pub fn stand(
    mut commands: Commands,
    said: Res<Said>,
    creator: Res<Creator>,
    mut figure: Query<(Entity, &mut Equipment, &mut Look), With<Figure>>,
    asset_server: Res<AssetServer>,
    map: Res<Map>,
    turn: Res<Turn>,
    mut bodies: Local<Vec<Handle<Gltf>>>,
) {
    let Some((worn, looks, _)) = said.0 else { return };
    let (equipment, look) = match creator.draft() {
        Some(draft) => (Equipment::default(), draft),
        None => (worn, looks.unwrap_or_else(|| Look::plain(People::default()))),
    };
    if creator.draft().is_some() && bodies.is_empty() {
        // Held, so one people's body stands as soon as it is chosen
        bodies.extend(People::all().map(|people| asset_server.load(format!("actors/{}-basic.glb", people.body()))));
    }
    if let Ok((standing, mut wears, mut looks)) = figure.single_mut() {
        if looks.people == look.people {
            wears.set_if_neq(equipment);
            looks.set_if_neq(look);
            return;
        }
        commands.entity(standing).despawn();
    }
    let typ: EntityType = crate::plugins::shell::preview_body(look.people);
    commands
        .spawn((
            Figure,
            crate::resources::OffWorld,
            typ,
            equipment,
            look,
            WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(actor::get_asset(typ)))),
            animator::Rig(asset_server.load(actor::get_asset(typ))),
            Transform {
                translation: STAGE,
                rotation: Quat::from_rotation_y(turn.current),
                scale: Vec3::splat(map.radius()),
            },
            RenderLayers::layer(LAYER),
        ))
        .observe(actor::ready);
}

/// Takes the figure off the stage as the server is lost: what the next
/// connection's character wears is not known until it says.
pub fn clear(mut commands: Commands, figure: Query<Entity, With<Figure>>, mut said: ResMut<Said>) {
    said.0 = None;
    for figure in &figure {
        commands.entity(figure).despawn();
    }
}

/// Puts every mesh that appears under the figure on the stage's layer:
/// the layer is not inherited, and pieces arrive as they are worn.
pub fn stage_layers(
    mut commands: Commands,
    meshes: Query<Entity, Added<Mesh3d>>,
    parents: Query<&ChildOf>,
    figures: Query<(), With<Figure>>,
) {
    for mesh in &meshes {
        let on_stage = parents.iter_ancestors(mesh).any(|a| figures.contains(a));
        if on_stage {
            commands.entity(mesh).insert(RenderLayers::layer(LAYER));
        }
    }
}

/// The camera draws only while the closeup is on screen.
pub fn activate(
    state: Res<CharacterPanelState>,
    stage: Res<State<Stage>>,
    mut camera: Query<&mut Camera, With<CloseupCamera>>,
) {
    if !state.is_changed() && !stage.is_changed() {
        return;
    }
    let Ok(mut camera) = camera.single_mut() else { return };
    camera.is_active = on_screen(&state, *stage.get());
}

/// Moves the camera to what is to be seen of the figure: the head where a
/// face or hair is being chosen, the whole of it otherwise.
pub fn frame(creator: Res<Creator>, map: Res<Map>, time: Res<Time>, mut camera: Query<&mut Transform, With<CloseupCamera>>) {
    let wanted = creator.frame().seen(map.radius());
    let Ok(mut camera) = camera.single_mut() else { return };
    if camera.translation == wanted.translation && camera.rotation == wanted.rotation {
        return;
    }
    let share = 1.0 - (-FRAME_SPEED * time.delta_secs()).exp();
    let near = camera.translation.distance(wanted.translation) < 1e-3;
    *camera = if near { wanted } else { Transform { translation: camera.translation + (wanted.translation - camera.translation) * share, rotation: camera.rotation.slerp(wanted.rotation, share), ..*camera } };
}

/// Left and right turn the figure a stop at a time, as they orbit the
/// camera in the world, and it settles toward the stop.
pub fn turn(
    mut keys: crate::systems::help::Keys,
    state: Res<CharacterPanelState>,
    stage: Res<State<Stage>>,
    creator: Res<Creator>,
    time: Res<Time>,
    mut turn: ResMut<Turn>,
    mut figure: Query<&mut Transform, With<Figure>>,
) {
    if on_screen(&state, *stage.get()) {
        // Outside the world the figure is the screen's own
        let mut keys = match stage.get() {
            Stage::Playing => keys.world(),
            _ if creator.is_open() => keys.of(Panel::Creator),
            _ => keys.of(Panel::Menu),
        };
        if keys.pressed(KeyCode::ArrowLeft, "Turn the figure left") {
            turn.target += TURN;
        }
        if keys.pressed(KeyCode::ArrowRight, "Turn the figure right") {
            turn.target -= TURN;
        }
    }
    let diff = turn.target - turn.current;
    if diff.abs() < 1e-4 {
        return;
    }
    turn.current += diff * (1.0 - (-TURN_SPEED * time.delta_secs()).exp());
    if let Ok(mut transform) = figure.single_mut() {
        transform.rotation = Quat::from_rotation_y(turn.current);
    }
}
