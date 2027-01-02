// AsBindGroup builds a SystemParam tuple that nests past the default 128.
#![recursion_limit = "256"]

mod components;
pub mod network;
mod plugins;
mod resources;
mod systems;

use std::{path::PathBuf, sync::LazyLock};

use bevy::{
    log::LogPlugin,
    pbr::ExtendedMaterial,
    prelude::*,
    render::error_handler::{ErrorType, RenderErrorHandler, RenderErrorPolicy},
};
use common_bevy::{
    components::*,
    message::*,
    plugins::nntree,
    resources::*,
};
use crate::{
    plugins::{
        console::DevConsolePlugin,
        diagnostics::DiagnosticsPlugin,
        ink::InkPlugin,
        lettering::LetteringPlugin,
        settings::SettingsPlugin,
        shell::ShellPlugin,
        signs::SignsPlugin,
        stone::StonePlugin,
        ui::UiPlugin,
        vignette::VignettePlugin,
        water::WaterPlugin,
    },
    resources::*,
    systems::{actor, animator, camera, combat, equipment, fallen, gathering, hiding, input, mount, movement, renet, struck, targeting, world}
};
#[cfg(feature = "admin")]
use crate::plugins::recorder;
use crate::plugins::shell::Stays;

/// The game's assets, what the asset server reads, the sounds and the
/// music's bank: the `assets` folder beside the executable, as a release
/// ships it, else the assets repo's checkout.
pub static ASSETS: LazyLock<PathBuf> = LazyLock::new(|| {
    std::env::current_exe().ok()
        .map(|client| client.with_file_name("assets"))
        .filter(|shipped| shipped.is_dir())
        .unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets").into())
});

fn setup(
    mut config_store: ResMut<GizmoConfigStore>,
) {
    let (_, light_config) = config_store.config_mut::<LightGizmoConfigGroup>();
    light_config.draw_all = false;
    light_config.color = LightGizmoColor::MatchLightColor;
}

/// Keeps what the client logs in a file beside its settings as well as
/// on its terminal: `client.log` in its data folder, or
/// `client-<name>.log` for the player `IDENTITY` names, and the run
/// before it as `.previous.log`. A bug report has what the terminal had.
fn log_file(_app: &mut App) -> Option<bevy::log::BoxedLayer> {
    use bevy::log::tracing_subscriber::{self, Layer};
    let folder = user_data::folder("client")?;
    std::fs::create_dir_all(&folder).ok()?;
    let stem = network::named("client");
    let path = folder.join(format!("{stem}.log"));
    let _ = std::fs::rename(&path, folder.join(format!("{stem}.previous.log")));
    let file = std::fs::File::create(&path).ok()?;
    Some(tracing_subscriber::fmt::layer().with_ansi(false).with_writer(std::sync::Mutex::new(file)).boxed())
}

fn main() {
    let mut app = App::new();
    app.add_plugins((DefaultPlugins
        .set(AssetPlugin {
            file_path: ASSETS.to_string_lossy().into_owned(),
            ..default()
        })
        .set(LogPlugin {
            level: bevy::log::Level::TRACE,
            // world=warn keeps the terrain pipeline's per-tile tracing spans
            // disabled — at debug they cost real time on the hot path. ureq
            // and rustls trace every chunk of the music banks' download.
            filter:
                "wgpu=error,naga=warn,polling=warn,winit=warn,offset_allocator=warn,gilrs=warn,\
                 cosmic_text=warn,renetcode=warn,renet=warn,client=trace,world=warn,bevy=warn,\
                 ureq=warn,ureq_proto=warn,rustls=warn".to_string(),
            custom_layer: log_file,
            ..default()
        }),
        (LetteringPlugin, SignsPlugin, StonePlugin),
        crate::network::NetworkPlugin,
        nntree::NNTreePlugin,
        DevConsolePlugin,
        DiagnosticsPlugin,
        crate::plugins::world_streaming::WorldStreamingPlugin,
        UiPlugin,
        VignettePlugin,
        WaterPlugin,
        crate::plugins::cover::CoverPlugin,
        MaterialPlugin::<ExtendedMaterial<StandardMaterial, crate::resources::TerrainExtension>>::default(),
        MaterialPlugin::<world::DiscMaterial>::default(),
        MaterialPlugin::<world::SkyMaterial>::default(),
        MaterialPlugin::<crate::systems::rope::RopeMaterial>::default(),
    ));
    app.add_plugins(MaterialPlugin::<world::GiantMaterial>::default());
    app.add_plugins((crate::plugins::horizon::HorizonPlugin, crate::plugins::icon::IconPlugin));
    app.add_plugins((SettingsPlugin, ShellPlugin, InkPlugin, crate::plugins::cel::CelPlugin, crate::systems::scene::plugin, crate::plugins::music::MusicPlugin, crate::plugins::sfx::SfxPlugin, crate::plugins::voices::VoicesPlugin, crate::plugins::weather::WeatherPlugin));
    #[cfg(target_os = "windows")]
    app.add_plugins(crate::plugins::window_menu::WindowMenuPlugin);

    // wgpu reports a validation error where a draw and its pass disagree,
    // and the default handler quits. A custom draw that misses a frame's
    // change of sample count says so this way, and the frame after it is
    // right: losing the client to one is worse than drawing it wrong.
    // A lost device is the one worth acting on.
    app.insert_resource(RenderErrorHandler(|error, _main, _render| match error.ty {
        ErrorType::DeviceLost => RenderErrorPolicy::Recover(default()),
        ErrorType::OutOfMemory => RenderErrorPolicy::StopRendering,
        ErrorType::Validation => RenderErrorPolicy::Ignore,
        ErrorType::Internal => RenderErrorPolicy::StopRendering,
    }));

    app.add_message::<Do>();
    app.add_message::<Try>();

    app.add_systems(Startup, (
        setup,
        (camera::setup, mount::warm).chain(),
        world::setup,
    ));


    // Keys move the character only while the world is played: loading, it
    // stands where the server put it.
    let playing = in_state(crate::plugins::shell::Stage::Playing);
    // Who has a key is settled behind the keys going down and before anything
    // reads one, or a press is read for one frame and by the order of another.
    app.add_systems(PreUpdate, crate::systems::focus::track.after(bevy::input::InputSystems));
    // The lock is worked before the arrows it changes the meaning of, and
    // both on whose body shuts which tile this frame.
    app.add_systems(PreUpdate, (common_bevy::systems::bodies::hold, crate::systems::lock::update, input::strike, input::update_keybits)
        .chain().after(renet::write_do).after(crate::systems::focus::track).run_if(playing));

    app.add_systems(FixedUpdate, (
        // Loading, the character is not in play, and no time passes for it
        input::tick.run_if(in_state(crate::plugins::shell::Stage::Playing)),
        input::do_confirm,
        movement::simulate_remote,
        common_bevy::components::status::tick_status,
        common_bevy::systems::combat::resources::regenerate_resources,
        common_bevy::systems::combat::resources::gather_guard,
    ));

    app.add_systems(FixedPostUpdate, (
        movement::predict_local_player,
    ));

    app.add_plugins(movement::Interpolation);
    app.add_systems(PreUpdate, (
        renet::write_do,
        renet::read_stream,
        crate::resources::rebase_origin,
        // Update takes what the server says of an actor in the frame of its
        // spawn, and finds it whole; placed about the origin once that has moved
        actor::do_spawn.after(renet::write_do).after(crate::resources::rebase_origin),
    ));

    app.add_systems(Update, (
        movement::apply_intent,
        movement::apply_displace,
        actor::update,
        (fallen::fall, fallen::go, fallen::respawn, fallen::show),
        animator::play_abilities,
        animator::update,
        targeting::update_targets, // Update hostile targets every frame (detects when targets move)
        targeting::update_ally_targets, // Update ally targets every frame (detects when allies move)
    ));

    // In admin builds the recorder's camera path and its script's calendar
    // stand in for these while it runs
    #[cfg(feature = "admin")]
    app.add_systems(Update, (camera::update.run_if(not(recorder::camera_free)), world::do_calendar.run_if(not(recorder::holds_clock))));
    #[cfg(not(feature = "admin"))]
    app.add_systems(Update, (camera::update, world::do_calendar));

    app.add_systems(Update, (
        combat::track,
        crate::systems::warn::update,
        struck::on_resolved,
        actor::do_incremental,
        // A Loc that arrives with a slide must see the Displacing marker the
        // slide inserted, so the slide handler runs (and its commands apply) first.
        movement::do_loc.after(movement::apply_displace),
        movement::do_teleport,
    ));

    app.add_systems(Update, (
        world::do_init,
        world::do_settings,
        // Told once, as the character enters or meets an actor, while the
        // world still loads
        (crate::systems::building::do_home, crate::systems::building::do_sheltered, crate::systems::building::do_sited, crate::systems::settlers::do_stopped, gathering::do_activity),
        (equipment::do_inventory, equipment::dress).chain(),
        renet::handle_pong,
        renet::periodic_ping,
        renet::track_latency,
        world::update,
    ));

    app.add_systems(Update, (
        gathering::request,
        crate::systems::aim::mark,
        gathering::do_loot,
        crate::systems::cries::cry,
        (crate::systems::building::request, crate::systems::building::update).chain(),
        crate::systems::building::update_claim,
        (crate::systems::raising::find, (crate::systems::raising::stand, crate::systems::bridges::stand)).chain().after(crate::systems::building::request).after(crate::systems::places::apply),
        // The wagon is asked after before a hail is let go, or the T that lets a settler be would look at its wagon
        (crate::systems::settlers::load, crate::systems::settlers::request, crate::systems::settlers::do_wants, crate::systems::talk::answer, crate::systems::settlers::do_loaded, crate::systems::settlers::update, crate::systems::settlers::update_wagon).chain(),
        (crate::systems::chart::request, crate::systems::chart::update).chain(),
        (equipment::hold, equipment::bind_held, equipment::stow).chain(),
        crate::systems::rune::bind,
        crate::systems::rope::throw,
        mount::request,
        (mount::saddle, mount::seat, crate::systems::trunk::find).chain(),
        crate::systems::waist::find,
        mount::ski,
        crate::systems::spine::find,
        crate::systems::loot_window::update,
        common_bevy::systems::movement::update_burden,
    ).run_if(in_state(crate::plugins::shell::Stage::Playing)));

    app.configure_sets(PostUpdate, camera::Follows.before(bevy::transform::TransformSystems::Propagate));
    app.add_systems(PostUpdate, (
        renet::send_try,
        world::follow_camera.in_set(camera::Follows),
        // Laid over what the clips made of the joints this frame
        (crate::systems::trunk::unbend, crate::systems::spine::unlay, crate::systems::waist::unturn, mount::straighten).before(bevy::app::AnimationSystems),
        (crate::systems::trunk::bend, crate::systems::spine::lay, crate::systems::waist::turn, mount::lean).after(bevy::app::AnimationSystems).before(bevy::transform::TransformSystems::Propagate),
        // A rope's ends are joints the animation moved this frame
        crate::systems::rope::draw.after(bevy::transform::TransformSystems::Propagate),
        // Bounds are lowered from where the camera now stands, once each
        // mesh has its own and before the view is culled by them
        crate::systems::curve::bound
            .after(bevy::transform::TransformSystems::Propagate)
            .after(bevy::camera::visibility::VisibilitySystems::CalculateBounds)
            .before(bevy::camera::visibility::VisibilitySystems::CheckVisibility),
    ));

    app.of_the_world(crate::resources::world_map);
    app.of_the_world(InputQueues::default);
    app.of_the_world(EntityMap::default);
    app.of_the_world(Server::default);
    app.of_the_world(crate::resources::RenderOrigin::default);
    app.of_the_world(common_bevy::haven::Haven::default);
    app.of_the_character(input::Settling::default);
    app.of_the_character(crate::systems::lock::Lock::default);
    app.init_resource::<common_bevy::systems::bodies::Held>();
    app.register_required_components::<common_bevy::components::ActorAttributes, common_bevy::components::activation::Cycle>();
    app.register_required_components::<common_bevy::components::ActorAttributes, common_bevy::systems::bodies::Shut>();
    app.init_resource::<crate::systems::rope::RopeKit>();
    app.init_resource::<common_bevy::tuning::Tuning>();
    app.init_resource::<common_bevy::settings::Settings>();
    app.of_the_character(gathering::LootWindow::default);
    app.of_the_character(crate::systems::building::BuildPanel::default);
    app.of_the_character(crate::systems::building::HomeHearth::default);
    app.of_the_character(crate::systems::building::Claims::default);
    app.of_the_character(crate::systems::building::Ghosts::default);
    app.of_the_character(crate::systems::raising::Unbuilt::default);
    app.of_the_character(crate::systems::building::Sheltered::default);
    app.of_the_character(crate::systems::aim::Offered::default);
    app.of_the_character(crate::systems::settlers::Hailed::default);
    app.of_the_character(crate::systems::settlers::Carted::default);
    app.of_the_character(crate::systems::settlers::Stopped::default);
    app.of_the_character(crate::systems::settlers::Loading::default);
    app.of_the_character(crate::systems::planning::Planning::default);
    app.add_systems(Update, (crate::systems::planning::request, crate::systems::planning::hear, crate::systems::planning::tell, crate::systems::planning::update).chain());
    app.init_resource::<crate::systems::chart::Reading>();
    app.add_observer(crate::systems::chart::part);
    app.of_the_character(crate::systems::chart::Maps::default);
    // Whatever the screen: a map sent while another stands is still kept
    app.add_systems(Update, crate::systems::chart::do_charted);
    app.add_systems(Startup, crate::systems::chart::recall);
    app.add_systems(Update, crate::systems::chart::keep);
    app.of_the_character(crate::systems::chart::Drawing::default);
    app.init_resource::<movement::Corrections>();
    app.init_resource::<crate::systems::focus::Focus>();
    app.init_resource::<crate::systems::help::Help>();
    app.of_the_character(camera::Look::default);
    app.add_systems(Startup, crate::systems::help::setup);
    app.add_systems(Update, crate::systems::help::show);
    app.init_resource::<hiding::HiddenMeshes>();

    #[cfg(feature = "admin")]
    app.add_plugins(recorder::RecorderPlugin);


    app.run();
}
