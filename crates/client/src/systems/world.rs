use std::collections::HashMap;
use std::f32::consts::PI;

use bevy::{
    camera::visibility::NoFrustumCulling,
    color::{ColorToComponents, Luminance},
    image::{ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    math::ops::*,
    mesh::MeshVertexBufferLayoutRef,
    pbr::{DistanceFog, FogFalloff, MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError},
    shader::ShaderRef,
    tasks::{block_on, futures_lite::future},
};
use bevy_light::{CascadeShadowConfig, CascadeShadowConfigBuilder, NotShadowCaster, NotShadowReceiver};

/// Illuminance of the sun at noon, in lux. The moon's share of it is what
/// the haze dims by at night.
const SUN_ILLUMINANCE: f32 = 10_000.;
/// Apparent diameters of the sun's and the moon's discs. Earth's are both
/// about half a degree; the sun's is six times that so it is more than
/// a dot in the frame, and the moon's is what its light asks for.
const SUN_ANGULAR_DIAMETER: f32 = 3_f32.to_radians();
const MOON_ANGULAR_DIAMETER: f32 = 6_f32.to_radians();
/// Illuminance of the moon when full, in lux: Earth's full moon gives a
/// quarter lux from half a degree, and light goes with apparent area, so
/// a moon so many times wider gives that many squared times as much.
const EARTH_MOON_LUX: f32 = 0.25;
const EARTH_MOON_ANGULAR_DIAMETER: f32 = 0.5_f32.to_radians();
const MOON_ILLUMINANCE: f32 = EARTH_MOON_LUX
    * (MOON_ANGULAR_DIAMETER / EARTH_MOON_ANGULAR_DIAMETER)
    * (MOON_ANGULAR_DIAMETER / EARTH_MOON_ANGULAR_DIAMETER);

/// The sky: a dome about the camera, past the discs and inside the far
/// plane, one colour everywhere but toward the sun, where a glow of the
/// sun's tint sits low under its bearing, and the haze at the horizon,
/// behind the frontier where the drawn world ends. Shaded by
/// `shaders/sky.wesl`. The clouds, and the leap season's fireballs above
/// them, are a deck of their own in front of the discs
/// (`plugins::weather::CloudDeck`).
#[derive(Component)]
pub struct SkyDome;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct SkyMaterial {
    /// To the sun, a unit vector, and in `w` the fire of a sunrise or a
    /// sunset ([`fire`]).
    #[uniform(0)]
    pub sun: Vec4,
    #[uniform(0)]
    pub base: LinearRgba,
    /// The fire's colour at the horizon and high on the dome.
    #[uniform(0)]
    pub ember: LinearRgba,
    #[uniform(0)]
    pub rose: LinearRgba,
    /// The sun's halo.
    #[uniform(0)]
    pub halo: LinearRgba,
    /// The camera's fog colour, which the sky is at the horizon.
    #[uniform(0)]
    pub haze: LinearRgba,
    /// In `x`, how far out the stars are; in `y`, the share of the sun
    /// the visitor covers; in `z`, how thick the weather's haze is, none
    /// in clear air.
    #[uniform(0)]
    pub night: Vec4,
    /// The columns of what takes a direction in the world to its place
    /// on the stars' sphere (`common_bevy::sky::turning`, undone).
    #[uniform(0)]
    pub turn_east: Vec4,
    #[uniform(0)]
    pub turn_up: Vec4,
    #[uniform(0)]
    pub turn_south: Vec4,
    /// The guide stars (`common_bevy::sky::guides`).
    #[uniform(0)]
    pub guides: [Vec4; common_bevy::sky::GUIDES],
    /// The pale band: its great circle's pole and its core
    /// (`common_bevy::sky::band`, `core`), and its glowing clouds
    /// (`nebulae`).
    #[uniform(0)]
    pub band: Vec4,
    #[uniform(0)]
    pub core: Vec4,
    #[uniform(0)]
    pub nebulae: [Vec4; 2],
    /// To the visitor where the bent sky shows it, a unit vector, and in `w` its radius
    /// as a chord.
    #[uniform(0)]
    pub visitor: Vec4,
    /// To the moon where the bent sky shows it, a unit vector, and in `w` its radius as
    /// a chord: no star shows across its disc, lit or dark.
    #[uniform(0)]
    pub moon: Vec4,
}

impl Material for SkyMaterial {
    fn vertex_shader() -> ShaderRef {
        SKY_VERTEX.into()
    }

    fn fragment_shader() -> ShaderRef {
        "shaders/sky.wesl".into()
    }

    /// The depth prepass places a mesh flat, and the dome is drawn bent:
    /// it is in no prepass, where it would stand in front of itself.
    fn enable_prepass() -> bool {
        false
    }

    /// The camera is inside the dome, so its inner faces must draw. It
    /// writes no depth: nothing is behind it, and the discs stand as far
    /// off as it does, where its flat faces would cut across them.
    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        if let Some(depth_stencil) = descriptor.depth_stencil.as_mut() {
            depth_stencil.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}

/// The dome's vertex stage: it is drawn on the world's curve
/// (`systems::curve`), so the sky bends down to the horizon as the ground
/// does.
const SKY_VERTEX: &str = "shaders/sky_vertex.wesl";

/// The dome's radius: past the cloud deck, inside the culling far plane
/// once it is bent.
fn sky_radius_wu() -> f32 {
    common_bevy::summary::reach_wu() * 1.4
}

/// How finely the dome is cut, in cuts to an edge of the icosahedron it
/// is made from: its faces are what carry its bend, and coarser ones
/// would have a star waver as it crossed from one to the next.
const SKY_FACETS: u32 = 24;

/// The sun's, the moon's and the visitor's discs in the sky, unlit and
/// unfogged, held `disc_distance_wu` from the camera where the bent sky
/// shows their body (`shown`). A disc is placed there whole and drawn
/// flat, so it stays round; bounds lowered as a bent mesh's are
/// (`curve::bound`) would cull it, so it is never culled.
#[derive(Component)]
#[require(NoFrustumCulling, Aloft)]
pub enum Disc { Sun, Moon, Visitor }

/// Where a disc stands from the camera, which carries it ([`follow_camera`]).
#[derive(Component, Default)]
pub struct Aloft(Vec3);

/// A disc's material: the lit hemisphere of a sphere facing the camera,
/// lit from `sun` in the disc's own frame, +z toward the camera, so the
/// moon's phase shows with its lit limb toward the sun and the sun is
/// full; the rest is the sky. The body's `face`, if it has one, is shown
/// once and whole, inscribed. Shaded by `shaders/disc.wesl`.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct DiscMaterial {
    #[uniform(0)]
    pub sun: Vec4,
    #[uniform(0)]
    pub color: LinearRgba,
    /// A nearer body across this one, which hides it: its centre and, in
    /// `z`, its radius, in this disc's radii.
    #[uniform(0)]
    pub bite: Vec4,
    #[texture(1)]
    #[sampler(2)]
    pub face: Option<Handle<Image>>,
}

/// The visitor's disc: the lit part of a wrecked, ringed world and its
/// rings, lit from `sun` and its rings square to `pole`, both in the
/// disc's own frame, +z toward the camera. Its `face` is a map wrapped
/// round the sphere and its `rings` a strip wrapped once round it, so
/// both repeat. Shaded by `shaders/giant.wesl`.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct GiantMaterial {
    #[uniform(0)]
    pub sun: Vec4,
    #[uniform(0)]
    pub pole: Vec4,
    #[uniform(0)]
    pub color: LinearRgba,
    /// The sun behind the disc: where its middle stands on it and, in
    /// `z`, its radius, in the visitor's radii; in `w`, whether it is
    /// behind at all. The rings' dust is alight about it.
    #[uniform(0)]
    pub behind: Vec4,
    #[texture(1)]
    #[sampler(2)]
    pub face: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub rings: Handle<Image>,
    /// The face's heights, place for place.
    #[texture(5)]
    #[sampler(6)]
    pub relief: Handle<Image>,
}

impl Material for GiantMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/giant.wesl".into()
    }

    /// Drawn after the sun's disc wherever its rings reach it. What blends
    /// is ordered by how far along the view its middle lies, which for two
    /// discs as far off as each other turns with the camera: this is more
    /// than that can differ by across the rings, and less than brings it
    /// in front of the clouds.
    fn depth_bias(&self) -> f32 {
        0.2 * disc_distance_wu()
    }

    /// The unlit part is the sky, dark across the visitor.
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
}

/// The visitor's disc reaches this many of its radii out, to hold its
/// rings: the same number as `REACH` in `shaders/giant.wesl`.
const GIANT_REACH: f32 = 2.7;
/// How far the visitor's pole leans from square to the plane the world
/// goes round it in: its rings open by as much, to either side, as the
/// world goes round.
const GIANT_LEAN: f32 = 0.45;
/// How bright the visitor's lit face stands, as the moon's does.
const GIANT_BRIGHTNESS: f32 = 1.5;

/// No body across a disc: one of no size, far off it.
const NO_BITE: Vec4 = Vec4::new(10., 0., 0., 0.);

impl DiscMaterial {
    fn new(face: Option<Handle<Image>>) -> Self {
        Self { sun: Vec4::Z, color: LinearRgba::WHITE, bite: NO_BITE, face }
    }
}

impl Material for DiscMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/disc.wesl".into()
    }

    /// The unlit part is the sky: nothing of a body is darker than it.
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
}

/// As far off as the dome, every disc. Past the frontier, so the ground
/// hides a disc as it sets.
fn disc_distance_wu() -> f32 {
    sky_radius_wu()
}

/// Where the bent sky shows a direction of the flat one, `toward`: the
/// way from the camera to the dome's point that way, dropped as the curve
/// drops it. The same turn as `shown` in `shaders/sky.wesl`.
fn shown(toward: Vec3) -> Vec3 {
    let at = toward * sky_radius_wu();
    (at - Vec3::Y * curve::drop(at.xz().length())).normalize()
}
/// The sun's disc over the sky's brightness: the sky is the same light
/// scattered, so at one the disc would sink into it. The moon's disc is
/// its face at the albedo painted, sunlit: about a clear day sky's
/// brightness, so it is faint by day and bright at dusk, and brighter
/// would flatten the face's relief against the tonemapper's shoulder.
const SUN_DISC_BRIGHTNESS: f32 = 4.0;
const MOON_DISC_BRIGHTNESS: f32 = 1.0;

/// When the sun rises, stands highest and sets, as fractions of the day
/// from midnight: a sixteen-hour day, its morning shorter than its
/// afternoon.
const SUNRISE: f32 = common_bevy::systems::NIGHT.1 as f32 / 24.;
const NOON: f32 = common_bevy::systems::NOON as f32 / 24.;
const SUNSET: f32 = common_bevy::systems::NIGHT.0 as f32 / 24.;
/// When the moon rises and sets: up from an hour before the sun sets
/// to an hour after it rises, so some light is always up. It stands highest
/// the same share of the way through its time up as the sun does through
/// its own, quick to rise and slow to set as the sun is: a quarter to one
/// in the morning, counted on from its rise.
const MOONRISE: f32 = 21. / 24.;
const MOONSET: f32 = 7. / 24.;
const MOON_HIGH: f32 = MOONRISE + (1. + MOONSET - MOONRISE) * (NOON - SUNRISE) / (SUNSET - SUNRISE);
/// The visitor, the ringed giant the world meets every year and goes once
/// round in a leap season. Its lit part and its rings are a disc of their own
/// (`GiantMaterial`); across the whole of it the sky is a deep violet by
/// day and by night, the stars and the sun behind it hidden, so its
/// unlit part is dark. It lights
/// nothing. Where it stands from the sun, how
/// near it is, and what the sun does meanwhile are
/// `common_bevy::sky::visit`'s; it is drawn on the sun's own track that
/// far behind the sun, so it meets the sun where the sun is.
///
/// How wide it is at a meeting, its nearest but for its drift through
/// the loop it holds the world on: so much wider than the sun drawn off
/// at a leap season's middle that it covers it for the sixteen hours of
/// that day's light, as the world goes round it.
const VISITOR_WIDE: f32 = 7.7_f32.to_radians();
/// Its width goes by this power of how near it is, and so falls off faster
/// than its distance alone would have it: a degree where it rounds the sun
/// half a year from a meeting, a spot on the sun's face.
const VISITOR_SHRINKS: f32 = 1.67;
/// The share of the sky's light left with the sun wholly covered, and of
/// the sun's halo, which stands about the dark disc.
const ECLIPSE_SKY: f32 = 0.02;
const ECLIPSE_HALO: f32 = 0.3;
/// The sun's light with the sun all but covered, linear: what comes round
/// the visitor comes cold and violet. The halo and what is left of the
/// disc are the light's colour, so they turn with it.
const ECLIPSE_LIGHT: Vec3 = Vec3::new(0.6, 0.5, 1.0);

/// The share of a disc of radius `r` covered by one of radius `over`
/// whose centre is `apart` from its own, all in one measure.
fn covered(apart: f32, r: f32, over: f32) -> f32 {
    if over <= 0. || apart >= r + over {
        return 0.;
    }
    if apart <= (over - r).abs() {
        return (over / r).min(1.).powi(2);
    }
    let lens = r * r * ((apart * apart + r * r - over * over) / (2. * apart * r)).acos()
        + over * over * ((apart * apart + over * over - r * r) / (2. * apart * over)).acos()
        - 0.5 * ((r + over - apart) * (apart + r - over) * (apart - r + over) * (apart + r + over)).sqrt();
    lens / (PI * r * r)
}

/// How far the sun's rise and set swing from east and west at the
/// season's height: its whole circle leans that far south and back.
const SEASON_SWING: f32 = 25_f32.to_radians();

/// A body's orbit angle at day fraction `t`: zero as it rises at `rise`,
/// π/2 at its zenith at `high`, π as it sets at `set`, 3π/2 at its nadir.
/// One smooth curve through the three: a cubic over each of the three
/// stretches between them, its pace at each of the three the harmonic
/// mean of the stretches' own either side, which keeps it turning one
/// way. So the sun eases from its quick morning into its slow afternoon
/// and its quicker night, and no body changes pace at once.
fn orbit(t: f32, rise: f32, high: f32, set: f32) -> f32 {
    // Each stretch: how long it lasts and how far it turns
    let stretches = [((high - rise).rem_euclid(1.), PI / 2.), ((set - high).rem_euclid(1.), PI / 2.), ((rise - set).rem_euclid(1.), PI)];
    let pace = |k: usize| stretches[k % 3].1 / stretches[k % 3].0;
    let at_start = |k: usize| 2. * pace(k) * pace(k + 2) / (pace(k) + pace(k + 2));
    let since_rise = (t - rise).rem_euclid(1.);
    let (mut from, mut turned) = (0., 0.);
    for (k, &(long, turns)) in stretches.iter().enumerate() {
        if since_rise < from + long || k == 2 {
            let u = (since_rise - from) / long;
            let (rise, eased_in, eased_out) = (u * u * (3. - 2. * u), u * (1. - u) * (1. - u), u * u * (u - 1.));
            return turned + turns * rise + long * (at_start(k) * eased_in + at_start(k + 1) * eased_out);
        }
        (from, turned) = (from + long, turned + turns);
    }
    unreachable!("the third stretch takes what is left of the day")
}

/// Unit direction to a body at orbit angle `a`: rising in the east (+x,
/// north being −z as `Heading` has it), setting in the west, its whole
/// circle leaning `tilt` toward the south.
fn toward(a: f32, tilt: f32) -> Vec3 {
    Vec3::new(cos(a), sin(a), tilt).normalize()
}

/// A body's light through the air, by its elevation: none at the horizon,
/// full and white this high. The sun climbs it in three quarters of an
/// hour of the day, which is how long a sunrise or a sunset lasts.
const CLEAR_ABOVE: f32 = 8_f32.to_radians();
/// The sky stays lit by a sun this far below the horizon, and reddens
/// from `GLOW_BELOW` up to `CLEAR_ABOVE`, so the glow is deepest around
/// the crossing: before the sun crests and after it sinks.
const TWILIGHT_BELOW: f32 = 10_f32.to_radians();
const GLOW_BELOW: f32 = 6_f32.to_radians();
/// The share of the sky's tint the haze carries. The haze is the whole
/// sky's light scattered on the way, mostly the pale overhead, so a red
/// dawn sky stands over a pale land and not a red mist.
const HAZE_TINT_SHARE: f32 = 0.3;

/// What the weather over the camera does to the light. A full deck takes
/// this share of the sun's and the moon's direct light and gives this much
/// more back as the sky's; rain and a storm darken both, and the clouds
/// grey the haze.
const CLOUD_SHADE: f32 = 0.85;
const CLOUD_AMBIENT: f32 = 0.6;
const RAIN_GLOOM: f32 = 0.3;
const STORM_GLOOM: f32 = 0.3;
const CLOUD_GREY: f32 = 0.7;
/// The weather's haze, per world unit, at a visibility of one half: a
/// surface `d` off keeps `exp(-density·d)` of its own colour and the haze
/// has the rest, and the density is this by `1/visibility − 1`, none in
/// clear air.
pub const HAZE_DENSITY: f32 = 2.6e-4;
/// The visibility under full mist, rain and storm: mist leaves a
/// hundredth of a surface some five hundred units off.
const MIST_VISIBILITY: f32 = 0.03;
const RAIN_VISIBILITY: f32 = 0.4;
const STORM_VISIBILITY: f32 = 0.7;
/// How much of the haze's veil full mist and full rain draw over the deck.
const MIST_VEIL: f32 = 0.95;
const RAIN_VEIL: f32 = 0.3;
/// The lightning's flash on the ground and in the haze, at full.
const FLASH_AMBIENT: f32 = 1_500.;
const FLASH_HAZE: f32 = 0.3;
/// A fireball's light, at its steady brightness, on the ground, in the
/// haze and over the clear sky.
const BLAZE_AMBIENT: f32 = 600.;
const BLAZE_HAZE: f32 = 0.06;
const BLAZE_SKY: f32 = 0.12;
/// The sunlit cloud against the sun's light, and the shaded underside
/// against the sky's colour.
const CLOUD_LIGHT: f32 = 0.95;
const CLOUD_UNDERSIDE: f32 = 0.6;
/// The leap season's pall by day: cloud over at least this much of the
/// sky whatever the fronts, and the light dimmed by this share, so noon is
/// dusky and the lightning shows. It lifts with the sky's light.
const OMEN_PALL: f32 = 0.9;
const OMEN_DUSK: f32 = 0.5;

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// The lowest the sun's light is cast from, in radians above the
/// horizon. A shadow is its caster's height over the tangent of the
/// light's elevation, and its tip moves as the inverse square of the
/// sine: under this a hill's shadow crosses the map and its tip runs
/// faster than a player as the sun climbs. The disc and the light's
/// strength and colour keep to the true sun.
pub(crate) const CAST_ABOVE: f32 = 14_f32.to_radians();

/// The direction the sun's light is cast from while the sun stands at
/// `toward`: its own while it is above [`CAST_ABOVE`], and under that the
/// same bearing raised to it.
fn cast_from(toward: Vec3) -> Vec3 {
    let flat = Vec2::new(toward.x, toward.z);
    if elevation(toward) >= CAST_ABOVE || flat.length_squared() < 1e-9 {
        return toward;
    }
    let flat = flat.normalize() * cos(CAST_ABOVE);
    Vec3::new(flat.x, sin(CAST_ABOVE), flat.y)
}

/// The fire of a sunrise or a sunset with the sun at elevation `e`, 0 to
/// 1: it builds from the first of twilight, burns fullest as the sun
/// crosses the horizon and a little above it, and is bleached out as the
/// sun's light turns white.
fn fire(e: f32) -> f32 {
    smoothstep(-TWILIGHT_BELOW, -1_f32.to_radians(), e) * (1. - smoothstep(2_f32.to_radians(), CLEAR_ABOVE, e))
}

/// How far out the stars are with the sun at elevation `e`, 0 to 1: none
/// until it is well under the horizon, all by the end of twilight.
fn starlit(e: f32) -> f32 {
    1. - smoothstep(-TWILIGHT_BELOW, -3_f32.to_radians(), e)
}

/// The fire's colours at their fullest, linear: the ember at the horizon,
/// brighter than white so it glares, and the rose it turns to higher up.
/// They go by the air the light comes through (`weather::Air`): gold and
/// peach through clean air to a deep red through dust, softened to rose
/// by damp, and paled where rain has lately washed it.
const EMBER_CLEAN: Vec3 = Vec3::new(1.5, 0.72, 0.28);
const ROSE_CLEAN: Vec3 = Vec3::new(0.95, 0.55, 0.45);
const EMBER_DUST: Vec3 = Vec3::new(1.7, 0.3, 0.03);
const ROSE_DUST: Vec3 = Vec3::new(0.8, 0.18, 0.24);
const EMBER_DAMP: Vec3 = Vec3::new(1.3, 0.45, 0.32);
const ROSE_DAMP: Vec3 = Vec3::new(0.9, 0.4, 0.58);
const DAMP_SHARE: f32 = 0.6;
const WASHED_SHARE: f32 = 0.7;
/// How much of the fire is left with the far sky toward the sun shut by
/// cloud, through air with no dust in it, and after rain: the three
/// multiply, so the whole of it burns only through dust under an open
/// far sky.
const FIRE_SHUT: f32 = 0.12;
const FIRE_CLEAN: f32 = 0.55;
const FIRE_WASHED: f32 = 0.65;

/// The fire's ember and rose through `air`, and the share of it that
/// burns.
fn crossing(air: common_bevy::weather::Air) -> (Vec3, Vec3, f32) {
    let through = |clean: Vec3, dust: Vec3, damp: Vec3| {
        clean.lerp(dust, air.dust).lerp(damp, DAMP_SHARE * air.damp).lerp(clean, WASHED_SHARE * air.washed)
    };
    let share = (FIRE_SHUT + (1. - FIRE_SHUT) * air.open)
        * (FIRE_CLEAN + (1. - FIRE_CLEAN) * air.dust)
        * (1. - (1. - FIRE_WASHED) * air.washed);
    (through(EMBER_CLEAN, EMBER_DUST, EMBER_DAMP), through(ROSE_CLEAN, ROSE_DUST, ROSE_DAMP), share)
}
/// The clouds the low sun has lit longest, and a cloud's hem against the
/// sun at the crossing; by day a hem is white. None glares: a cloud
/// brighter than white draws as a white blot about the sun.
const GOLD: Vec3 = Vec3::new(1.1, 0.66, 0.27);
const GILT: Vec3 = Vec3::new(1.15, 0.95, 0.68);
const HEM_BY_DAY: f32 = 1.05;
/// The share of the horizon's ember a cloud's underside burns at.
const CLOUD_EMBER: f32 = 0.65;
/// The share of the crossing's rays a high sun still sends through the
/// gaps in the clouds.
const RAYS_BY_DAY: f32 = 0.3;

/// Where the low sun's light has reached on the cloud deck with the sun
/// at elevation `e`, along the sun's bearing from the camera as a share
/// of the way to the horizon: the deck is lit from there toward the
/// sun. The sun under the horizon lights the deck from beneath, the far
/// clouds on its own side first and the whole deck as it crosses.
fn caught_from(e: f32) -> f32 {
    0.95 - 2.1 * smoothstep(-9_f32.to_radians(), 0.5_f32.to_radians(), e)
}

/// The clear sky overhead while the fire burns: the day's blue gone deep.
const DUSK_SKY: Vec3 = Vec3::new(0.09, 0.16, 0.5);
/// The sun's halo, the same by day and at the crossing: a brighter one
/// whitens the sky further out, and the sun grows as it nears the horizon.
const HALO: f32 = 0.5;
/// The share of it left as the sun stands on the horizon, where its direct
/// light is spent, and how far under the sun is when the last of it goes.
const HALO_LOW: f32 = 0.8;
const HALO_UNDER: f32 = 3_f32.to_radians();
/// The clear sky on a moonless night: never black, so the stars stand on
/// a deep blue.
const NIGHT_SKY: Vec3 = Vec3::new(0.0035, 0.006, 0.016);
/// How much of the stars a full moon high in the sky washes out.
const MOON_WASH: f32 = 0.5;

/// Elevation of a direction above the horizontal, in radians.
fn elevation(toward: Vec3) -> f32 {
    toward.y.asin()
}

/// A body's direct light at elevation `e`, as a share of its full.
fn direct(e: f32) -> f32 {
    smoothstep(0., CLEAR_ABOVE, e)
}

/// The colour of a `share` of a body's light: the air takes the blue
/// first, so it is red as the share goes and white at full.
fn tint(share: f32) -> Color {
    Color::linear_rgb(1., share, share)
}

use crate::{
    components::{Moon, Sun},
    plugins::weather::{CloudDeck, CloudMaterial, SkyWeather, DECK_HEIGHT},
    systems::{camera::HAZE_COLOR, curve},
    resources::{
        LodTriangleStats, LoadedChunks,
        Server, SummaryMesh, SummaryMeshBuildResult, SummaryMeshState, SummaryMeshes,
        TerrainMaterial,
    },
};
use common_bevy::{
    components::*,
    message::{Event, *},
    systems::*,
};

pub fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut disc_materials: ResMut<Assets<DiscMaterial>>,
    mut giant_materials: ResMut<Assets<GiantMaterial>>,
    mut sky_materials: ResMut<Assets<SkyMaterial>>,
    assets: Res<AssetServer>,
) {
    commands.insert_resource(
        GlobalAmbientLight {
            color: Color::WHITE,
            brightness: 10.,
            ..default()});

    commands.spawn((
        DirectionalLight {
            shadow_maps_enabled: true,
            shadow_depth_bias: 0.02,
            // In texels, over the half width of the filter that reads the
            // maps: under it, a face the sun grazes shades itself in stripes.
            shadow_normal_bias: 1.8,
            // What the shaders tell the sun by (`shaders/horizon.wesl`):
            // every other light keeps it set.
            affects_lightmapped_mesh_diffuse: false,
            ..default()},
        Transform::default(),
        Sun::default()));
    commands.spawn((
        DirectionalLight {
            shadow_maps_enabled: false,
            color: Color::WHITE,
            ..default()},
        Transform::default(),
        Moon::default()));

    commands.spawn((
        Mesh3d(meshes.add(Sphere::new(sky_radius_wu()).mesh().ico(SKY_FACETS).expect("a sphere subdivides"))),
        MeshMaterial3d(sky_materials.add(SkyMaterial {
            sun: Vec4::X,
            base: LinearRgba::BLACK,
            ember: LinearRgba::BLACK,
            rose: LinearRgba::BLACK,
            halo: LinearRgba::BLACK,
            haze: LinearRgba::BLACK,
            night: Vec4::ZERO,
            turn_east: Vec4::X,
            turn_up: Vec4::Y,
            turn_south: Vec4::Z,
            guides: common_bevy::sky::guides(),
            band: common_bevy::sky::band().extend(0.),
            core: common_bevy::sky::core().extend(0.),
            nebulae: common_bevy::sky::nebulae(),
            visitor: Vec4::X,
            moon: Vec4::X,
        })),
        Transform::default(),
        NotShadowCaster,
        NotShadowReceiver,
        SkyDome));

    // The moon's face declares its mip chain; the sampler reads it,
    // trilinear, so the disc small in the frame is the face's mean.
    let moon_face = assets
        .load_builder()
        .with_settings(|settings: &mut ImageLoaderSettings| {
            settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
        })
        .load("textures/moon.dds");
    // A map that goes round its body meets itself at its edge.
    let wrapped = |path: &'static str| {
        assets
            .load_builder()
            .with_settings(|settings: &mut ImageLoaderSettings| {
                settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                    address_mode_u: bevy::image::ImageAddressMode::Repeat,
                    address_mode_v: bevy::image::ImageAddressMode::Repeat,
                    ..ImageSamplerDescriptor::linear()
                });
            })
            .load(path)
    };
    let disc = |diameter: f32| Circle::new(disc_distance_wu() * (diameter / 2.).tan()).mesh().resolution(48);
    for (which, diameter, face) in [(Disc::Sun, SUN_ANGULAR_DIAMETER, None), (Disc::Moon, MOON_ANGULAR_DIAMETER, Some(moon_face))] {
        commands.spawn((
            Mesh3d(meshes.add(disc(diameter))),
            MeshMaterial3d(disc_materials.add(DiscMaterial::new(face))),
            Transform::default(),
            NotShadowCaster,
            NotShadowReceiver,
            which));
    }
    commands.spawn((
        Mesh3d(meshes.add(Circle::new(disc_distance_wu() * (VISITOR_WIDE / 2.).tan() * GIANT_REACH).mesh().resolution(48))),
        MeshMaterial3d(giant_materials.add(GiantMaterial {
            sun: Vec4::Z,
            pole: Vec4::Y,
            color: LinearRgba::WHITE,
            behind: Vec4::ZERO,
            face: wrapped("textures/visitor.dds"),
            rings: wrapped("textures/visitor-rings.dds"),
            relief: wrapped("textures/visitor-relief.dds"),
        })),
        Transform::default(),
        NotShadowCaster,
        NotShadowReceiver,
        Disc::Visitor));
}

pub fn do_init(
    mut reader: MessageReader<Do>,
    mut server: ResMut<Server>,
    time: Res<Time>,
) {
    for message in reader.read() {
        let Do { event: Event::Init { dt, calendar, .. } } = message else { continue };
        let dt = *dt;
        let client_now = time.elapsed().as_millis();
        server.sync(dt, client_now);
        server.calendar = *calendar;
        server.last_ping_time = client_now;
    }
}

/// Takes the world's calendar as an admin changed it.
pub fn do_calendar(
    mut reader: MessageReader<Do>,
    mut server: ResMut<Server>,
) {
    for message in reader.read() {
        let Do { event: Event::Calendar { calendar } } = message else { continue };
        server.calendar = *calendar;
    }
}

/// Takes the server's settings as it tells of them.
pub fn do_settings(mut reader: MessageReader<Do>, mut settings: ResMut<common_bevy::settings::Settings>) {
    for message in reader.read() {
        let Do { event: Event::Settings { settings: told } } = message else { continue };
        settings.set_if_neq(*told);
    }
}


#[allow(clippy::type_complexity)]
pub fn update(
    time: Res<Time>,
    mut q_sun: Query<(&mut DirectionalLight, &mut Transform, &mut CascadeShadowConfig), (With<Sun>,Without<Moon>)>,
    mut q_moon: Query<(&mut DirectionalLight, &mut Transform), (With<Moon>,Without<Sun>)>,
    mut a_light: ResMut<GlobalAmbientLight>,
    mut clear: ResMut<ClearColor>,
    mut q_camera: Query<&mut DistanceFog>,
    mut q_discs: Query<(&Disc, &mut Aloft, &mut Transform, Option<&MeshMaterial3d<DiscMaterial>>, Option<&MeshMaterial3d<GiantMaterial>>), (Without<Sun>, Without<Moon>)>,
    mut disc_materials: ResMut<Assets<DiscMaterial>>,
    mut giant_materials: ResMut<Assets<GiantMaterial>>,
    q_sky: Query<&MeshMaterial3d<SkyMaterial>, With<SkyDome>>,
    mut sky_materials: ResMut<Assets<SkyMaterial>>,
    (weather, q_clouds, mut cloud_materials): (Res<SkyWeather>, Query<&MeshMaterial3d<CloudMaterial>, With<CloudDeck>>, ResMut<Assets<CloudMaterial>>),
    server: Res<Server>,
    player_query: Query<&Loc, With<crate::components::Viewed>>,
    (mut lean, video): (ResMut<crate::plugins::horizon::SunLean>, Res<crate::plugins::settings::VideoSettings>),
) {
    // The sky keeps wall-clock time (`Server::wall`), whole milliseconds
    // until each fraction below. The sun keeps the clock's hour, noon at
    // 12:00; its path swings with the year's phase, and the moon's phase
    // runs once per season. The year the sky keeps is the visit's: where
    // the world meets the visitor, and as far on as the sun has moved
    // among the stars since, which is the year's own turning but through
    // a leap season.
    let wall = server.wall(server.now(time.elapsed().as_millis()));
    let dtd = (wall % DAY_MS) as f32 / DAY_MS as f32;
    let dtm = (wall - Date::season_start(wall)) as f32 / SEASON_MS as f32;
    let (round, taken) = Date::visitor(wall);
    let visit = common_bevy::sky::visit(round as f32, taken);
    let dty = VISIT_FROM as f32 / (4 * SEASON_MS) as f32 + visit.sun;
    // The sun's disc, as a share of its own, by how far off the sun is.
    let s_near = 1. / visit.far;

    // sun
    let (mut s_light, mut s_transform, mut cascade_config) = q_sun.single_mut().expect("no result in q_sun");
    let s_orbit = orbit(dtd, SUNRISE, NOON, SUNSET);
    let s_tilt = tan(SEASON_SWING) * cos(dty * 2. * PI);
    let s_toward = toward(s_orbit, s_tilt);
    let s_elevation = elevation(s_toward);
    if lean.0 != s_tilt {
        lean.0 = s_tilt;
    }

    // The visitor: behind the sun on the sun's track by as much of a day
    // as it stands east of it, and as wide as it is near.
    let (v_behind, v_wide) = (visit.east, VISITOR_WIDE * visit.near.powf(VISITOR_SHRINKS));
    let toward_of = |day: f32| toward(orbit(day, SUNRISE, NOON, SUNSET), s_tilt);
    let v_toward = toward_of(dtd - v_behind);
    let open = 1. - covered(shown(s_toward).angle_between(shown(v_toward)), s_near * SUN_ANGULAR_DIAMETER / 2., v_wide / 2.);

    let s_direct = direct(s_elevation);
    let sky_bright = smoothstep(-TWILIGHT_BELOW, CLEAR_ABOVE, s_elevation) * (ECLIPSE_SKY + (1. - ECLIPSE_SKY) * open);
    // The stars' dark: the night's, or the sun wholly covered.
    let dark = starlit(s_elevation).max(1. - smoothstep(0., 0.05, open));
    // The sky is the sun's light scattered, so it turns with it: under a
    // deck the sky's light is most of what reaches the ground.
    let eclipsed = Vec3::ONE.lerp(ECLIPSE_LIGHT, 1. - open);
    let sky_tint = tint(smoothstep(-GLOW_BELOW, CLEAR_ABOVE, s_elevation));
    // The weather over the camera: the deck takes the direct light and
    // gives some back as the sky's, and rain, a storm and the leap
    // season's pall darken both.
    let here = weather.here;
    let pall = weather.omen * sky_bright;
    let cover = here.cover.max(OMEN_PALL * pall);
    let dusk = 1. - OMEN_DUSK * pall;
    let shaded = 1. - CLOUD_SHADE * cover;
    let gloom = (1. - RAIN_GLOOM * here.rain - STORM_GLOOM * here.storm) * dusk;
    let s_color = tint(s_direct).to_linear().to_vec3().lerp(ECLIPSE_LIGHT, 1. - open);
    s_light.color = Color::linear_rgb(s_color.x, s_color.y, s_color.z);
    s_light.illuminance = SUN_ILLUMINANCE * s_direct * open * shaded * gloom;
    *s_transform = Transform::from_translation(cast_from(s_toward) * 1_000.).looking_at(Vec3::ZERO, Vec3::Y);

    // The sky: lit through twilight, reddened around the crossing, and
    // the ambient is its light on the ground, blue as it is overhead, and
    // the lightning's and the fireballs' while they burn.
    let sky_light = Vec3::new(0.7 + 0.3 * sky_bright, 0.8 + 0.2 * sky_bright, 1.0) * eclipsed
        * (800. * sky_bright * (1. + CLOUD_AMBIENT * cover) * gloom + FLASH_AMBIENT * weather.flash)
        + BLAZE_AMBIENT * weather.blaze;
    a_light.brightness = sky_light.max_element();
    let hue = sky_light / a_light.brightness.max(1e-6);
    a_light.color = Color::linear_rgb(hue.x, hue.y, hue.z);

    // moon
    let (mut m_light, mut m_transform) = q_moon.single_mut().expect("no result in q_moon");
    let m_orbit = orbit(dtd, MOONRISE, MOON_HIGH, MOONSET);
    let m_toward = toward(m_orbit, 0.);
    // The month turns the moon from full to new and back: its light is
    // its lit fraction, and its disc is lit from that far round from the
    // camera, on the sun's side.
    let m_elongation = dtm * 2. * PI;
    let m_lit = (1. + cos(m_elongation)) / 2.;
    let m_phase = 0.1 + 0.9 * m_lit;
    let m_clear = MOON_ILLUMINANCE * m_phase * direct(elevation(m_toward));
    m_light.illuminance = m_clear * shaded * gloom;
    *m_transform = Transform::from_translation(m_toward * 1_000.).looking_at(Vec3::ZERO, Vec3::Y);

    // The sky is the sun's light scattered, so it carries the sky's
    // brightness and the moon's share at night, with the sun's tint as a
    // glow toward the sun; the haze carries the brightness and a share
    // of the tint. Neither stays daylight-grey over a dark ground. The
    // clear sky is the same over any weather, seen through its gaps; the
    // haze is the air about the camera, greyed under the deck, darkened
    // by the rain and lit by the flash.
    let moon = m_light.color.to_linear().to_vec3() * (m_clear / SUN_ILLUMINANCE);
    let sky_tint = sky_tint.to_linear().to_vec3();
    let lit = |tint: Vec3| LinearRgba::from_vec3(HAZE_COLOR.to_linear().to_vec3() * (tint * eclipsed * sky_bright + moon));
    let haze = lit(Vec3::ONE.lerp(sky_tint, HAZE_TINT_SHARE)).to_vec3();
    let grey = LinearRgba::from_vec3(haze).luminance();
    let haze = LinearRgba::from_vec3(
        haze.lerp(Vec3::splat(grey), CLOUD_GREY * cover) * gloom
            + Vec3::splat(FLASH_HAZE * weather.flash * grey.max(0.05))
            + BLAZE_HAZE * weather.blaze,
    );
    clear.0 = haze.into();
    let mut fog = q_camera.single_mut().expect("no result in q_camera");
    fog.color = haze.into();
    let visibility = (1. - (1. - MIST_VISIBILITY) * here.mist)
        * (1. - (1. - RAIN_VISIBILITY) * here.rain)
        * (1. - (1. - STORM_VISIBILITY) * here.storm);
    // The clear day has no haze: the weather's alone closes in.
    let density = HAZE_DENSITY * (1. / visibility - 1.);
    fog.falloff = FogFalloff::Exponential { density };
    // The fire of the crossing: lit by what light is left, dimmed by the
    // weather, and made of the air its light comes through; the stars
    // come out as it dies, less under a bright moon.
    // A covered sun lights no air past the horizon, so it raises no
    // fire, and what a part-covered one raises is its light's colour.
    let sunward = s_toward.xz().try_normalize().unwrap_or(Vec2::X);
    let air = weather.forecast.air(wall, weather.at.0, weather.at.1, (sunward.x as f64, sunward.y as f64));
    let (ember, rose, share) = crossing(air);
    // The halo is the sun's own glare, not the fire's: it stands about
    // the disc until the disc is under, through whatever far cloud lets.
    let s_glare = s_direct.max(HALO_LOW * air.open.max(FIRE_SHUT) * smoothstep(-HALO_UNDER, 1_f32.to_radians(), s_elevation));
    // Its colour low down is the fire's, not the light's: the light on
    // the ground goes to pure red, too dark a colour to glare.
    let s_glow = (ember / ember.max_element()).lerp(Vec3::ONE, s_direct).lerp(ECLIPSE_LIGHT, 1. - open);
    let burning = fire(s_elevation) * open * share;
    let left = (0.3 + 0.7 * sky_bright) * gloom;
    let (ember, rose) = (ember * left * eclipsed, rose * left * eclipsed);
    let stars = dark * (1. - MOON_WASH * m_lit * direct(elevation(m_toward))) * gloom;
    let bearing = s_toward.xz().try_normalize().unwrap_or(Vec2::X).extend(burning).extend(s_toward.y);
    if let Some(mut sky) = q_sky.single().ok().and_then(|m| sky_materials.get_mut(&m.0)) {
        let sphere = Mat3::from_quat(common_bevy::sky::turning(dtd, dty).inverse());
        sky.sun = s_toward.extend(burning);
        let day = lit(Vec3::ONE).to_vec3().lerp(DUSK_SKY * left, 0.9 * burning);
        sky.base = LinearRgba::from_vec3(day + BLAZE_SKY * weather.blaze + NIGHT_SKY * dark);
        sky.ember = LinearRgba::from_vec3(ember);
        sky.rose = LinearRgba::from_vec3(rose);
        sky.halo = LinearRgba::from_vec3(s_glow * HALO * s_glare * (ECLIPSE_HALO + (1. - ECLIPSE_HALO) * open) * gloom * (1. - 0.6 * cover));
        sky.haze = haze;
        sky.night = Vec4::new(stars, 1. - open, 1. - visibility, 0.);
        sky.visitor = shown(v_toward).extend(2. * sin(v_wide / 4.));
        sky.moon = shown(m_toward).extend(2. * sin(MOON_ANGULAR_DIAMETER / 4.));
        (sky.turn_east, sky.turn_up, sky.turn_south) = (sphere.x_axis.extend(0.), sphere.y_axis.extend(0.), sphere.z_axis.extend(0.));
    }

    // The deck: lit white as the sky is bright, its underside the sky's
    // own colour shaded, so a cloud the low sun has not reached stands
    // dark; about the crossing the sun's light caught from beneath, on
    // the hems and through the gaps; the weather over each place is the
    // map's. A far cloud fades by the fog's rule.
    if let Some(mut clouds) = q_clouds.single().ok().and_then(|m| cloud_materials.get_mut(&m.0)) {
        let light = eclipsed * sky_bright + moon;
        let reaching = smoothstep(-7_f32.to_radians(), -2_f32.to_radians(), s_elevation) * gloom * open;
        clouds.light = LinearRgba::from_vec3(light * CLOUD_LIGHT * dusk);
        clouds.shade = LinearRgba::from_vec3(lit(Vec3::ONE).to_vec3().lerp(light, 0.3) * CLOUD_UNDERSIDE * dusk);
        clouds.glow = LinearRgba::from_vec3(ember * CLOUD_EMBER);
        clouds.rose = LinearRgba::from_vec3(rose);
        clouds.gold = LinearRgba::from_vec3(GOLD * left * eclipsed);
        clouds.lining = LinearRgba::from_vec3(GILT.lerp(Vec3::splat(HEM_BY_DAY), s_direct)).with_alpha(reaching);
        clouds.bearing = bearing;
        clouds.dawn = Vec4::new(caught_from(s_elevation), (1.5 * burning).min(1.), s_direct * open, burning.max(RAYS_BY_DAY * s_direct * open));
        clouds.deck = Vec4::new(DECK_HEIGHT, density, weather.flash, OMEN_PALL * pall);
        clouds.frame = weather.frame;
        clouds.drift = weather.drift.extend(0.).extend(0.);
        clouds.veil = LinearRgba { alpha: (MIST_VEIL * here.mist + RAIN_VEIL * here.rain).min(1.), ..haze };
        clouds.bolts = weather.bolts;
        clouds.bolt_looks = weather.bolt_looks;
        clouds.meteor_tails = weather.meteor_tails;
        clouds.meteor_paths = weather.meteor_paths;
        clouds.blaze = weather.blaze.extend(0.);
    }

    // Each disc faces the camera from where the bent sky shows its body,
    // in its light's colour; the ground occludes it as it sets. Its light
    // is measured in `flat`, its frame in the flat sky, which the bend
    // turns whole; what lies across it, by where each is shown.
    for (disc, mut aloft, mut transform, material, giant) in &mut q_discs {
        let toward = match disc { Disc::Sun => s_toward, Disc::Moon => m_toward, Disc::Visitor => v_toward };
        let flat = Quat::from_rotation_arc(Vec3::Z, -toward);
        aloft.0 = shown(toward) * disc_distance_wu();
        transform.rotation = Quat::from_rotation_arc(toward, shown(toward)) * flat;
        if let Disc::Visitor = disc {
            transform.scale = Vec3::splat((v_wide / VISITOR_WIDE).max(1e-4));
            let Some(mut material) = giant.and_then(|giant| giant_materials.get_mut(&giant.0)) else { continue };
            // The sun as the visitor has it, from where each stands.
            let light = (s_toward * visit.far - v_toward * visit.off).try_normalize().unwrap_or(Vec3::Y);
            // Its pole leans from square to the plane it and the sun move
            // in, a way that holds among the stars as the world goes round.
            let ahead = toward_of(dtd - v_behind + 0.002);
            let along = (ahead - v_toward * ahead.dot(v_toward)).try_normalize().unwrap_or(Vec3::X);
            let (sin_round, cos_round) = (std::f32::consts::TAU * visit.bearing).sin_cos();
            let pole: Vec3 = v_toward.cross(along) * cos(GIANT_LEAN) + (v_toward * cos_round + along * sin_round) * sin(GIANT_LEAN);
            material.sun = (flat.inverse() * light).extend(0.);
            material.pole = (flat.inverse() * pole.normalize()).extend(0.);
            material.color = LinearRgba::WHITE * GIANT_BRIGHTNESS;
            let across = transform.rotation.inverse() * shown(s_toward);
            let radius = tan(v_wide / 2.).max(1e-5);
            material.behind = if across.z < 0. {
                (across.xy() / -across.z / radius).extend(s_near * tan(SUN_ANGULAR_DIAMETER / 2.) / radius).extend(1.)
            } else {
                Vec4::ZERO
            };
            continue;
        }
        let Some(mut material) = material.and_then(|material| disc_materials.get_mut(&material.0)) else { continue };
        match disc {
            Disc::Sun => {
                material.color = s_light.color.to_linear() * SUN_DISC_BRIGHTNESS;
                // Where the visitor stands on the sun's disc, in its radii.
                transform.scale = Vec3::splat(s_near);
                let across = transform.rotation.inverse() * shown(v_toward);
                let radius = s_near * tan(SUN_ANGULAR_DIAMETER / 2.);
                material.bite = if v_wide > 0. && across.z < 0. {
                    (across.xy() / -across.z / radius).extend(tan(v_wide / 2.) / radius).extend(0.)
                } else {
                    NO_BITE
                };
            }
            Disc::Moon => {
                let facing = -m_toward;
                let sunward = (s_toward - s_toward.dot(facing) * facing).try_normalize().unwrap_or(Vec3::Y);
                let light = facing * cos(m_elongation) + sunward * sin(m_elongation).abs();
                material.sun = (flat.inverse() * light).extend(0.);
                material.color = m_light.color.to_linear() * MOON_DISC_BRIGHTNESS;
            }
            Disc::Visitor => {}
        }
    }

    // The shadow maps together reach as far as the tiles are drawn: they
    // are for what stands on the ground, which stands as models to that edge
    // and as cards past it, and the ground's own shadows are drawn from its
    // horizons at any distance (`plugins::horizon`). With fewer drawn, the
    // nearest are, each where it is with all of them.
    // maximum_distance is measured from the camera, not the player, so
    // add the camera-to-player distance.
    if player_query.single().is_ok() {
        use crate::systems::camera::{CAMERA_DISTANCE, MAX_GAMEPLAY_FOV, camera_height};
        let height = camera_height(MAX_GAMEPLAY_FOV);
        let camera_to_player = (CAMERA_DISTANCE * CAMERA_DISTANCE + height * height).sqrt();
        let first = camera_to_player * FINE_SHADOWS_PAST_PLAYER;
        let whole = camera_to_player + common_bevy::summary::threshold_horiz(0);
        let maps = video.shadows.maps().max(1);
        let max_dist = first * (whole / first).powf((maps - 1) as f32 / (SUN_MAPS - 1) as f32);
        let current_max = cascade_config.bounds.last().copied().unwrap_or(0.0);
        if (max_dist - current_max).abs() > 1.0 {
            *cascade_config = CascadeShadowConfigBuilder {
                num_cascades: maps,
                maximum_distance: max_dist,
                // Bounds are distances from the camera, and the far shot
                // stands this far from the player: a nearer bound spends
                // the finest map there on the air between them.
                first_cascade_far_bound: first,
                ..default()
            }.into();
        }
    }
}

/// How many shadow maps the sun has with all of them drawn.
pub const SUN_MAPS: usize = 4;

/// How far the finest shadow map reaches, in the far shot's distances
/// to the player: past the player, so its far seam never lies at their feet
/// and the ground they act on is all in it.
const FINE_SHADOWS_PAST_PLAYER: f32 = 1.3;

/// Keeps the sky dome centred on the camera and the discs where they stand
/// from it. After camera movement (`camera::Follows`), so neither lags a
/// frame and the dome never shows its own horizon.
pub fn follow_camera(
    camera: Query<&Transform, (With<Camera3d>, Without<SkyDome>, Without<Disc>, Without<crate::systems::closeup::CloseupCamera>)>,
    mut sky: Query<&mut Transform, (With<SkyDome>, Without<Disc>)>,
    mut discs: Query<(&Aloft, &mut Transform), With<Disc>>,
) {
    let Ok(cam) = camera.single() else { return };
    for mut transform in &mut sky {
        transform.translation = cam.translation;
    }
    for (aloft, mut transform) in &mut discs {
        transform.translation = cam.translation + aloft.0;
    }
}

/// Camera movement (WU) that forces a region re-evaluation even without new
/// map or cache data. Band edges are player-centric — without this, bands
/// only advance on chunk/summary arrival and then snap in bursts.
const REEVAL_MOVE_WU: f32 = 16.0;

/// Hysteresis margin on band edges: a region refines/coarsens only when it
/// is clearly past the threshold. Existing meshes within the margin survive
/// (keep set); new meshes only build inside the crisp band (needed set).
/// Prevents threshold flapping as the player oscillates near a band edge.
const BAND_HYSTERESIS_MARGIN: f32 = 0.08;

/// World-space center of a mesh region.
fn region_center_world(key: &common_bevy::summary_mesh::MeshRegionKey) -> (f32, f32) {
    let origin = key.origin();
    common_bevy::geometry::flat_top_tile_center(origin.q, origin.r, 1.0)
}

/// How many region meshes build at once.
const MAX_MESH_TASKS: usize = 16;

/// Dispatches async builds of the tiles' mesh regions round the player.
pub fn dispatch_summary_tasks(
    mut commands: Commands,
    loaded_chunks: Res<LoadedChunks>,
    map: Res<common_bevy::resources::map::Map>,
    mut summary_meshes: ResMut<SummaryMeshes>,
    (places, solved): (Res<crate::systems::places::Places>, Res<crate::systems::far::Solved>),
    client_timers: Res<crate::resources::Metrics>,
    edges: Res<crate::resources::EdgeCenters>,
    origin: Res<crate::resources::RenderOrigin>,
    player_query: Query<&Transform, With<crate::components::Viewed>>,
    mut last_eval_pos: Local<Option<Vec3>>,
    mut last_eval_edges: Local<HashMap<u32, Vec2>>,
    mut backlog: Local<bool>,
) {
    // The camera's world position, for the regions: the player is drawn
    // about the render origin.
    let camera_pos = player_query.single().ok().map(|t| origin.world(t.translation));

    let map_changed = map.take_changed();
    let moved = match (*last_eval_pos, camera_pos) {
        (Some(prev), Some(pos)) => prev.distance_squared(pos) >= REEVAL_MOVE_WU * REEVAL_MOVE_WU,
        (None, Some(_)) => true,
        _ => false,
    };
    // A lagging edge catching up sweeps its own sets across the ground, so
    // it re-evaluates as the player does.
    let edge_moved = edges.0.iter().any(|(r, c)| {
        last_eval_edges.get(r).map_or(true, |p| p.distance_squared(*c) >= REEVAL_MOVE_WU * REEVAL_MOVE_WU)
    });
    // A run that exhausted its budget leaves a backlog, picked up next frame.
    let data_changed = map_changed;
    // A region changed while it was being built wants another once that is done,
    // when nothing else has changed
    let owed = summary_meshes.states.values().any(|state| state.wants_build(summary_meshes.epoch, true));
    if !data_changed && !moved && !edge_moved && !*backlog && !owed {
        return;
    }
    *backlog = false;
    if data_changed {
        summary_meshes.epoch += 1;
    }
    let epoch = summary_meshes.epoch;
    if let Some(pos) = camera_pos {
        *last_eval_pos = Some(pos);
    }
    *last_eval_edges = edges.0.clone();
    let _t = client_timers.time(&common::metrics::client::SUMMARY_DISPATCH);

    // Local-data boundary: the largest circle inside guaranteed chunk
    // coverage (the hexagonal chunk set's APOTHEM — the circumradius
    // over-claims by ~80 WU in edge directions): the server streams chunks
    // to FIXED_STREAM_RADIUS.
    let local_boundary = common_bevy::chunk::FIXED_STREAM_APOTHEM_WU;

    // Local regions: camera-dependent (bands within streaming radius).
    // `needed` is the crisp band assignment (what to build); `keep` widens
    // each band edge by the hysteresis margin (what may survive).
    let (needed, keep): (
        std::collections::HashSet<common_bevy::summary_mesh::MeshRegionKey>,
        std::collections::HashSet<common_bevy::summary_mesh::MeshRegionKey>,
    ) = match camera_pos {
        Some(pos) => {
            let regions = |at: Vec2, margin: f32| {
                compute_band_regions(at, &loaded_chunks.chunks, margin, local_boundary)
            };
            let mut n = regions(pos.xz(), 0.0);
            let mut k = regions(pos.xz(), BAND_HYSTERESIS_MARGIN);
            // An edge lagging the player draws both its levels around its
            // own centre until it catches up: what it waits on is built,
            // and what it shows survives.
            for centre in edges.0.values() {
                if centre.distance_squared(pos.xz()) < 1e-4 {
                    continue;
                }
                n.extend(regions(*centre, 0.0));
                k.extend(regions(*centre, BAND_HYSTERESIS_MARGIN));
            }
            k.extend(n.iter().copied());
            (n, k)
        }
        None => {
            // No camera yet — can't compute local regions.
            // Re-arm map changed so we retry once the player spawns.
            if map_changed { map.force_changed(); }
            (std::collections::HashSet::new(), std::collections::HashSet::new())
        }
    };

    // Evict mesh regions outside the keep set — but only once every needed
    // region overlapping the stale region's footprint has a live entity.
    // Coverage never drops during a band transition (build-before-evict):
    // the old level's plate stays until its replacement is on screen.
    let stale: Vec<common_bevy::summary_mesh::MeshRegionKey> = summary_meshes
        .states
        .keys()
        .filter(|k| !keep.contains(k))
        .copied()
        .collect();
    for key in stale {
        let (kx, kz) = region_center_world(&key);
        let k_half = 0.5 * common_bevy::summary::mesh_region_extent_wu(key.r);
        let covered = needed.iter().all(|n| {
            let (nx, nz) = region_center_world(n);
            let n_half = 0.5 * common_bevy::summary::mesh_region_extent_wu(n.r);
            let dx = nx - kx;
            let dz = nz - kz;
            let reach = k_half + n_half;
            if dx * dx + dz * dz > reach * reach {
                return true; // doesn't overlap the stale region
            }
            summary_meshes
                .states
                .get(n)
                .map_or(false, |s| s.entity.is_some())
        });
        if !covered {
            continue; // replacement not on screen yet — hold the old mesh
        }
        summary_meshes.drop_region(&key, &mut commands);
    }

    // Dispatch build tasks for needed regions, nearest-first so the terrain
    // in front of the camera fills before the horizon.
    let pool = bevy::tasks::AsyncComputeTaskPool::get();
    let mut mesh_dispatched = 0;
    let mut queued = 0;

    // One drawn past what is needed is kept as the map has it, too
    let kept = summary_meshes.states.iter().filter(|(key, state)| state.stale && keep.contains(key) && !needed.contains(key)).map(|(key, _)| key);
    let mut ordered: Vec<(f32, common_bevy::summary_mesh::MeshRegionKey)> = needed
        .iter()
        .chain(kept)
        .map(|region_key| {
            let (wx, wz) = region_center_world(region_key);
            let d2 = camera_pos.map_or(0.0, |pos| {
                let dx = wx - pos.x;
                let dz = wz - pos.z;
                dx * dx + dz * dz
            });
            (d2, *region_key)
        })
        .collect();
    ordered.sort_by(|a, b| a.0.total_cmp(&b.0));

    for (_, region_key) in ordered {
        // Whether to build is the state's to say (`SummaryMeshState::wants_build`)
        let tiles_loaded = true;
        if summary_meshes.states.get(&region_key).is_some_and(|state| !state.wants_build(epoch, tiles_loaded)) {
            continue;
        }

        if mesh_dispatched >= MAX_MESH_TASKS {
            queued += 1;
            continue;
        }

        let rk = region_key;
        let map_snap = map.clone();
        let places_snap = places.clone();
        let world = solved.0.clone();
        let metrics = client_timers.clone();

        let task = pool.spawn(async move {
            let start = std::time::Instant::now();
            let built = collect_and_build_summary_mesh(rk, &map_snap, &places_snap, &world);
            metrics.record(&common::metrics::client::MESH_BUILD, start.elapsed().as_secs_f64() * 1000.0);
            built
        });

        if let Some(state) = summary_meshes.states.get_mut(&region_key) {
            state.task = Some(task);
            state.epoch = epoch;
            state.tiles_loaded = tiles_loaded;
            state.stale = false;
        } else {
            summary_meshes.states.insert(
                region_key,
                SummaryMeshState {
                    task: Some(task),
                    entity: None,
                    mesh_handle: None,
                    tri_count: 0,
                    bytes: 0,
                    asked: std::time::Instant::now(),
                    cover: Vec::new(),
                    models_spawned: false,
                    waiting: false,
                    tiles_loaded,
                    stale: false,
                    epoch,
                },
            );
        }
        mesh_dispatched += 1;
    }

    // Regions left undispatched with the budget spent are picked up next frame.
    summary_meshes.queued = queued;
    client_timers.record(&common::metrics::client::MESH_WAITING, queued as f64);
    client_timers.record(&common::metrics::client::MESH_BUDGET, MAX_MESH_TASKS as f64);
    *backlog = queued > 0;
}

/// Active bands out to the reach, the same bound the server's producer
/// covers to. `margin` widens it for the keep set.
fn horizon_bands(margin: f32) -> Vec<common_bevy::summary::Band> {
    common_bevy::summary::compute_active_bands(common_bevy::summary::reach_wu() * (1.0 + margin))
}

/// How far an edge left behind moves for each unit the player does: it
/// closes on the player as fast again as the player goes. An edge moves
/// only as the player moves, so the ground morphs by where the player
/// stands and never by the clock, which would go on
/// morphing the ground after the player had stopped.
const EDGE_CATCH_UP: f32 = 2.0;

/// Points around an edge's circle at which both levels must be on screen
/// before the edge moves there. Two degrees apart: closer than any region
/// is wide at the distance of any edge.
const EDGE_SAMPLES: u32 = 180;

/// How far behind the player an edge may fall, as a fraction of its
/// radius, before it snaps to the player: a teleport, or a wait for data
/// that outlasts a walk. Beyond it the plate the edge holds is far from
/// where its level is due, and for the finest level its tiles may be gone.
const EDGE_MAX_LAG: f32 = 0.5;

/// Upload the band cut: each edge's centre, each level's band, and the
/// morph strip inside its outer edge. Regions are built whole and the
/// shaders drop fragments outside the band, so band edges follow the
/// player with no rebuild. An edge moves only where both its levels are
/// drawn, and only as the player does.
/// The edges live in world coordinates, the frame of the region lattice;
/// the uniform carries them as rendered, the frame the shaders see.
pub fn update_terrain_cut(
    mut materials: ResMut<Assets<crate::resources::TerrainMaterialAsset>>,
    terrain_material: Res<TerrainMaterial>,
    summary_meshes: Res<SummaryMeshes>,
    mut edges: ResMut<crate::resources::EdgeCenters>,
    mut card_band: ResMut<crate::resources::CardBand>,
    render_origin: Res<crate::resources::RenderOrigin>,
    player_query: Query<&Transform, With<crate::components::Viewed>>,
    mut stood: Local<Option<Vec2>>,
    (water_material, mut waters): (Res<crate::plugins::water::WaterMaterial>, ResMut<Assets<crate::plugins::water::Water>>),
    mut inks: Query<&mut crate::plugins::ink::Ink, Without<crate::resources::OffWorld>>,
) {
    let Some(origin) = player_query.single().ok().map(|t| render_origin.world(t.translation)) else { return };

    let bands = horizon_bands(0.0);
    let target = origin.xz();
    let stepped = stood.replace(target).map_or(0.0, |was| was.distance(target));
    advance_edges(&mut edges.0, &bands, target, stepped, &summary_meshes);

    // The lines give way at every edge a level morphs toward.
    let mut seams = [Vec4::ZERO; crate::plugins::ink::SEAMS];
    let morphing = bands[..1].iter().map(|band| level_cut(band.r, &bands, &edges.0, target).rendered(render_origin.world_vec().xz())).filter(|cut| cut.fade > 0.0);
    for (seam, cut) in seams.iter_mut().zip(morphing) {
        *seam = cut.outer_center.extend(cut.outer).extend(cut.fade);
    }
    for mut ink in &mut inks {
        if ink.seams != seams {
            ink.seams = seams;
        }
    }

    // A material is written only where its cut, a switch or the render
    // origin has changed: a changed material is prepared again and every
    // region wearing it specialised again, which for the terrain is every
    // mesh it has.
    let terrain_origin = crate::resources::TerrainOrigin::of(&render_origin);
    let mut band = *card_band;
    for (&r, handle) in &terrain_material.by_level {
        // The far ground begins under the tiles' last stretch and runs
        // out whole: the world's curve is what ends it.
        let cut = match r {
            0 => level_cut(r, &bands, &edges.0, target),
            _ => crate::resources::TerrainCut { outer: f32::MAX, fade: 0.0, settle: 0.0, ..level_cut(r, &bands, &edges.0, target) },
        }
        .rendered(render_origin.world_vec().xz());
        let Some(material) = materials.get(handle) else { continue };
        let extension = &material.extension;
        if extension.cut != cut || extension.origin != terrain_origin {
            if let Some(mut material) = materials.get_mut(handle) {
                material.extension.cut = cut;
                material.extension.origin = terrain_origin;
            }
        }
        // The ring is the tiles' own outer edge, with their ground's
        // overlap.
        if r == 0 {
            // The tiles' water goes solid as their ground lands.
            let seam = if cut.fade > 0.0 { cut.outer_center.extend(cut.outer - cut.fade).extend(cut.outer - cut.settle) } else { Vec4::ZERO };
            if waters.get(&water_material.0).is_some_and(|water| water.extension.seam() != seam) {
                if let Some(mut water) = waters.get_mut(&water_material.0) {
                    water.extension.meet(seam);
                }
            }
            band.center = cut.outer_center;
            band.inner = if cut.fade > 0.0 { cut.outer } else { 0.0 };
            band.overlap = cut.fade;
        }
    }
    card_band.set_if_neq(band);
}

/// Move the tiles' edge's centre toward `target`, where the player now
/// stands having `stepped` that far this frame, as far as the tiles are on
/// screen around where it would go: the edge never uncovers ground whose
/// tiles are not drawn. An edge with the player goes with the player; one
/// left behind closes by `EDGE_CATCH_UP` of each step, and holds while
/// the player stands. The edge is keyed by the tiles' level.
fn advance_edges(
    edges: &mut HashMap<u32, Vec2>,
    bands: &[common_bevy::summary::Band],
    target: Vec2,
    stepped: f32,
    meshes: &SummaryMeshes,
) {
    let paired = bands.len().saturating_sub(1);
    edges.retain(|r, _| bands[..paired].iter().any(|b| b.r == *r));
    for fine in &bands[..paired.min(1)] {
        let radius = fine.outer_wu;
        let centre = edges.entry(fine.r).or_insert(target);
        let lag = centre.distance(target);
        if lag < 1e-2 || lag > EDGE_MAX_LAG * radius {
            *centre = target;
            continue;
        }
        let next = *centre + (target - *centre) * (stepped * EDGE_CATCH_UP / lag).min(1.0);
        if next != *centre && edge_is_drawn(next, radius, meshes) {
            *centre = next;
        }
    }
}

/// Whether the tiles are on screen all around the circle: under each of
/// `EDGE_SAMPLES` points on it their region has an entity. The islands'
/// meshes past them stand whole wherever they are drawn.
fn edge_is_drawn(centre: Vec2, radius: f32, meshes: &SummaryMeshes) -> bool {
    let region_lat = common_bevy::summary::mesh_region_lattice();
    let tiles = common_bevy::summary::summary_lattice(0);
    (0..EDGE_SAMPLES).all(|i| {
        let a = i as f32 / EDGE_SAMPLES as f32 * std::f32::consts::TAU;
        let (sq, sr) = tiles.cell_at(centre + Vec2::new(a.cos(), a.sin()) * radius);
        let (mn, mm) = region_lat.cell_id(sq, sr);
        meshes.states.get(&common_bevy::summary_mesh::MeshRegionKey { r: 0, mn, mm }).is_some_and(|s| s.entity.is_some())
    })
}

/// How far inside the finer level's edge level `r` begins: the finer
/// level's last cell, where its vertices lie on this surface. Its
/// triangles there are chords of it, under it wherever a crease or a face
/// of this level crosses one, and a sightline over such a chord at the
/// edge would pass under this level's ground and out through it.
fn lap_wu(r: u32) -> f32 {
    common_bevy::summary::finer_level(r).map_or(0.0, common_bevy::summary::summary_outer_radius_wu)
}

/// Level `r`'s cut: its band, with the morph strip inside its outer edge,
/// complete a cell short of it. The outermost band ends at the horizon and
/// morphs nowhere. The level begins under the finer one's last cell
/// ([`lap_wu`]), where the finer surface has become this one and stands
/// over it by the levels' depth bias; anything drawn further under the
/// finer level's strip would show through wherever it stands higher. Each
/// circle is centred where its edge is (`edges`), or on the player where
/// the edge has not been placed.
fn level_cut(
    r: u32,
    bands: &[common_bevy::summary::Band],
    edges: &HashMap<u32, Vec2>,
    target: Vec2,
) -> crate::resources::TerrainCut {
    use common_bevy::summary::{finer_level, level_band, summary_outer_radius_wu, transition_wu};
    let (band, outermost) = level_band(r, bands);
    let (outer, fade, settle) =
        if outermost { (f32::MAX, 0.0, 0.0) } else { (band.outer_wu, transition_wu(r), summary_outer_radius_wu(r)) };
    let centre_of = |edge: Option<u32>| edge.and_then(|e| edges.get(&e)).copied().unwrap_or(target);
    crate::resources::TerrainCut {
        inner_center: centre_of(finer_level(r)),
        outer_center: centre_of(Some(r)),
        inner: (band.inner_wu - lap_wu(r)).max(0.0),
        outer,
        fade,
        settle,
        rank: common_bevy::summary::LOD_LEVELS.iter().position(|&level| level == r).unwrap_or(0) as f32,
    }
}

/// The mesh regions a player standing on `loc` is drawn once every chunk
/// the server streams round it has arrived: what a loading world counts
/// its building against, a number that holds still while the chunks come.
pub fn regions_when_streamed(loc: &common_bevy::components::Loc) -> std::collections::HashSet<common_bevy::summary_mesh::MeshRegionKey> {
    let chunks = common_bevy::chunk::calculate_visible_chunks(common_bevy::chunk::loc_to_chunk(**loc), common_bevy::chunk::FIXED_STREAM_RADIUS)
        .into_iter()
        .collect();
    let (wx, wz) = common_bevy::geometry::flat_top_tile_center(loc.q, loc.r, 1.0);
    compute_band_regions(Vec2::new(wx, wz), &chunks, 0.0, common_bevy::chunk::FIXED_STREAM_APOTHEM_WU)
}

/// The mesh regions the tiles' band wants around `at`, gated on loaded
/// chunks within `local_boundary_wu`, the extent the Map can serve. The
/// band's annulus reaches `LEAD_WU` past its edge, so a region is built
/// before the edge comes to it; `margin` widens it further: 0.0 for
/// building, more for the keep set for eviction.
fn compute_band_regions(
    at: Vec2,
    loaded_chunks: &std::collections::HashSet<common_bevy::chunk::ChunkId>,
    margin: f32,
    local_boundary_wu: f32,
) -> std::collections::HashSet<common_bevy::summary_mesh::MeshRegionKey> {
    use common_bevy::summary_mesh::{visible_mesh_regions_in_band, visible_mesh_regions_in_band_ungated};

    // The tiles' band alone is meshed by regions: the ground past it is
    // the islands' own meshes (`systems::relief`).
    let bands = &horizon_bands(margin)[..1];
    let mut all_regions = std::collections::HashSet::new();

    for band in bands {
        // A region is asked for if its footprint overlaps the band, so every
        // fragment the cut keeps has geometry behind it: it is built whole,
        // and the cut (`update_terrain_cut`) confines it to its band.
        let half_extent = 0.5 * common_bevy::summary::mesh_region_extent_wu(band.r);
        let (win_inner, win_outer) = (band.inner_wu, band.outer_wu);
        let lead = common_bevy::summary::LEAD_WU;
        let band_inner = (win_inner * (1.0 - margin) - lap_wu(band.r) - lead - half_extent).max(0.0);
        let band_outer = win_outer * (1.0 + margin) + lead + half_extent;

        if band_inner < local_boundary_wu {
            // As far as every tile is streamed, those a loaded chunk is under
            let gated_outer = band_outer.min(local_boundary_wu);
            let regions = visible_mesh_regions_in_band(
                band.r,
                at.x,
                at.y,
                band_inner,
                gated_outer,
                loaded_chunks,
            );
            all_regions.extend(regions);
        }
        if band_outer > local_boundary_wu {
            // Past it, any whose footprint the band may still show
            let inner = band_inner.max(local_boundary_wu);
            let regions = visible_mesh_regions_in_band_ungated(
                band.r,
                at.x,
                at.y,
                inner,
                band_outer,
            );
            all_regions.extend(regions);
        }
    }

    all_regions
}

/// Builds a region of the tiles' mesh from the map, off the main thread:
/// its ground with what is hollow under it, its water, and the cover and
/// dens standing on it, each in the colours of its island's biome. Until every tile
/// of the region and the ring round it has come, and the cloud of each island with
/// land there, the build yields nothing, and the region is dispatched
/// again as tiles stream in.
fn collect_and_build_summary_mesh(
    region_key: common_bevy::summary_mesh::MeshRegionKey,
    map: &common_bevy::resources::map::Map,
    places: &crate::systems::places::Places,
    world: &world::World,
) -> SummaryMeshBuildResult {
    let height = |q: i32, r: i32| -> Option<common::grid::Ground> { map.ground_at(q, r) };
    let tile_water = |q: i32, r: i32| -> Option<common::grid::Water> { map.water_running_at(q, r) };
    let hollow = |q: i32, r: i32| map.under_at(q, r);
    let bends = |q: i32, r: i32| map.bends_at(q, r);
    // The islands with land in the region, two where they stand a strait apart: the
    // sea's floor is of no biome's colour.
    let land = common_bevy::summary::mesh_region_lattice().tiles_in_cell((region_key.mn, region_key.mm)).filter(|&(q, r)| height(q, r).is_some_and(|ground| ground.z >= 0));
    let islands: std::collections::HashSet<world::CellId> = land.filter_map(|(q, r)| world.cell_of(q, r)).collect();
    let biomes: Option<Vec<common::Biome>> = islands.into_iter().map(|cell| world.biome(cell)).collect();
    let ground = biomes.as_ref().and_then(|_| common_bevy::summary_mesh::build_summary_mesh_region(0, region_key, &height, &bends, Some(&hollow)));
    let (Some(biomes), Some(ground)) = (biomes, ground) else {
        return SummaryMeshBuildResult {
            positions: Vec::new(),
            normals: Vec::new(),
            uv: Vec::new(),
            indices: Vec::new(),
            tri_count: 0,
            water: Default::default(),
            cover: Vec::new(),
        };
    };
    // The biome at a place from the region's origin tile.
    let origin = region_key.origin();
    let biome = |at: Vec2| match biomes[..] {
        [] => common::Biome::Meadow,
        [one] => one,
        _ => {
            let (q, r) = common_bevy::summary::summary_lattice(0).cell_from((origin.q, origin.r), at);
            world.cell_of(q, r).and_then(|cell| world.biome(cell)).unwrap_or(common::Biome::Meadow)
        }
    };
    let mut result = smr_to_result(ground, biome);
    let w = common_bevy::summary_mesh::build_water_mesh_region(0, region_key, &tile_water, &height, &bends, Some(&hollow));
    result.water = crate::resources::WaterGeometry { positions: w.positions, normals: w.normals, falls: w.falls, courses: w.courses, indices: w.indices, fall_indices: w.fall_indices };
    result.cover = crate::plugins::cover::place_cover(region_key, map, &height);
    result.cover.extend(crate::plugins::cover::place_dens(region_key, places, map, &height));
    for stood in &mut result.cover {
        stood.biome = biome(stood.translation.xz());
    }
    result
}

/// The built geometry as the main thread takes it, its buffers moved in.
fn smr_to_result(smr: common_bevy::summary_mesh::SummaryMeshResult, biome: impl Fn(Vec2) -> common::Biome) -> SummaryMeshBuildResult {
    SummaryMeshBuildResult {
        uv: smr.ground_uv(biome),
        positions: smr.positions,
        normals: smr.normals,
        indices: smr.indices,
        tri_count: smr.tri_count,
        water: Default::default(),
        cover: Vec::new(),
    }
}

/// Build a Bevy Mesh from raw geometry buffers. The ground's material
/// reads a surface to morph each vertex onto, which is the vertex's own:
/// `ground` meshes carry it, the water none. `uv` is what the mesh
/// carries in its texture coordinates' place, nothing where empty.
pub(crate) fn build_bevy_mesh(positions: &[[f32; 3]], normals: &[[f32; 3]], uv: &[[f32; 2]], indices: &[u32], ground: bool) -> Mesh {
    use bevy::render::render_resource::PrimitiveTopology;
    use bevy::asset::RenderAssetUsages;
    use bevy_mesh::Indices;

    let verts: Vec<Vec3> = positions.iter().map(|p| Vec3::from_array(*p)).collect();
    let norms: Vec<Vec3> = normals.iter().map(|n| Vec3::from_array(*n)).collect();
    let vert_count = verts.len();

    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, verts)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, if uv.len() == vert_count { uv.to_vec() } else { vec![[0.0f32, 0.0]; vert_count] })
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, norms)
    .with_inserted_indices(Indices::U32(indices.to_vec()));
    if !ground {
        return mesh;
    }
    let own: Vec<[f32; 4]> = positions.iter().zip(normals).map(|(p, n)| [n[0], n[1], n[2], p[1]]).collect();
    mesh.with_inserted_attribute(crate::resources::ATTRIBUTE_COARSE_SURFACE, own)
}

/// Poll completed summary mesh tasks, upload their meshes, spawn/update
/// entities. A region's geometry is final when its task completes: regions
/// share corners by construction, so nothing is stitched afterwards.
pub fn poll_summary_meshes(
    mut commands: Commands,
    mut summary_meshes: ResMut<SummaryMeshes>,
    origin: Res<crate::resources::RenderOrigin>,
    map: Res<common_bevy::resources::map::Map>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut tri_stats: ResMut<LodTriangleStats>,
    mut terrain_material: ResMut<TerrainMaterial>,
    mut materials: ResMut<Assets<crate::resources::TerrainMaterialAsset>>,
    water_material: Res<crate::plugins::water::WaterMaterial>,
    client_timers: Res<crate::resources::Metrics>,
) {
    let _t = client_timers.time(&common::metrics::client::SUMMARY_POLL);

    // Poll async tasks; the region keeps its cover, to spawn once the kit
    // has loaded.
    let mut builds = Vec::new();
    for (&key, state) in summary_meshes.states.iter_mut() {
        let Some(task) = &mut state.task else { continue };
        let Some(mut result) = block_on(future::poll_once(task)) else { continue };
        state.task = None;
        state.cover = std::mem::take(&mut result.cover);
        state.waiting = result.tri_count == 0;
        if result.tri_count > 0 {
            builds.push((key, result));
        }
    }

    // Upload meshes, spawn/update entities.
    for (key, build) in builds {

        let mesh = build_bevy_mesh(&build.positions, &build.normals, &build.uv, &build.indices, true);
        let mesh_handle = meshes.add(mesh);

        let state = summary_meshes.states.get_mut(&key).unwrap();
        state.mesh_handle = Some(mesh_handle.clone());
        state.tri_count = build.tri_count;
        // Position, normal, texture coordinate and morph target to a
        // vertex, and the indices.
        state.bytes = build.positions.len() * (12 + 12 + 8 + 16) + build.indices.len() * 4;

        let entity = match state.entity {
            Some(entity) => {
                commands.entity(entity).insert(Mesh3d(mesh_handle));
                // The water and the cover are the ground's children:
                // rebuilt with it.
                commands.entity(entity).despawn_related::<Children>();
                entity
            }
            None => {
                let entity = commands
                    .spawn((
                        Mesh3d(mesh_handle),
                        MeshMaterial3d(terrain_material.for_level(key.r, &mut materials)),
                        Transform::from_translation(origin.render_tile(&map, key.origin())),
                        // The land's shadows are drawn from its heights
                        // (`plugins::horizon`), never from a shadow map.
                        NotShadowCaster,
                        SummaryMesh,
                    ))
                    .id();
                state.entity = Some(entity);
                client_timers.record(&common::metrics::client::MESH_SHOWN, state.asked.elapsed().as_secs_f64());
                entity
            }
        };
        state.models_spawned = false;

        if !build.water.indices.is_empty() {
            // The water's shader reads how each vertex stands by a fall,
            // and the way its water runs, where a mesh's two sets of
            // texture coordinates go.
            let water = build_bevy_mesh(&build.water.positions, &build.water.normals, &[], &build.water.indices, false)
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, build.water.falls.clone())
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, build.water.courses.clone());
            commands.entity(entity).with_child((
                Mesh3d(meshes.add(water)),
                MeshMaterial3d(water_material.0.clone()),
                Transform::IDENTITY,
                bevy_light::NotShadowCaster,
                crate::resources::WaterMesh,
            ));
        }
        if !build.water.fall_indices.is_empty() {
            let falls = build_bevy_mesh(&build.water.positions, &build.water.normals, &[], &build.water.fall_indices, false)
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, build.water.falls.clone())
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, build.water.courses.clone());
            commands.entity(entity).with_child((
                Mesh3d(meshes.add(falls)),
                MeshMaterial3d(water_material.1.clone()),
                Transform::IDENTITY,
                bevy_light::NotShadowCaster,
                crate::resources::WaterMesh,
            ));
        }
    }

    // Diagnostics.
    let mut total_tris = 0u64;
    let mut mesh_count = 0u32;
    let mut mesh_bytes = 0u64;
    tri_stats.per_band.clear();
    for (&region_key, state) in summary_meshes.states.iter() {
        if state.entity.is_some() {
            total_tris += state.tri_count as u64;
            mesh_bytes += state.bytes as u64;
            mesh_count += 1;
            let entry = tri_stats.per_band.entry(region_key.r).or_insert((0, 0));
            entry.0 += state.tri_count as u64;
            entry.1 += 1;
        }
    }
    tri_stats.total_tris = total_tris;
    tri_stats.mesh_count = mesh_count;
    tri_stats.mesh_bytes = mesh_bytes;
    tri_stats.async_mesh = summary_meshes.states.values().filter(|s| s.task.is_some()).count() as u32;
}


#[cfg(test)]
mod tests {
    use super::*;

    /// A body across the sun covers none of it apart, all of it over it
    /// when it is the wider, and more the nearer it comes.
    #[test]
    fn a_body_covers_more_of_the_sun_the_nearer_it_comes() {
        let (r, over) = (1., 1.5);
        assert_eq!((covered(2.5, r, over), covered(0.4, r, over), covered(1., r, 0.)), (0., 1., 0.));
        assert!((covered(0., r, 0.5) - 0.25).abs() < 1e-6, "a smaller one covers its own area");
        let mut last = 0.;
        for step in (0..=50).rev() {
            let share = covered(step as f32 * 0.05, r, over);
            assert!(share >= last - 1e-5 && (0. ..=1.).contains(&share));
            last = share;
        }
    }

    /// The sun and the moon are each above the horizon exactly from
    /// their rise to their set and highest at their own hour; each orbit
    /// runs on one way without a break, and its pace never changes at
    /// once. The sun is quick through its short morning, slow through
    /// its long afternoon and quicker again by night.
    #[test]
    fn the_sun_and_the_moon_keep_their_hours_at_an_even_changing_pace() {
        // Half-minute samples, so none lands on a rise or a set.
        let step = 1. / 1440.;
        for (rise, high, set) in [(SUNRISE, NOON, SUNSET), (MOONRISE, MOON_HIGH, MOONSET)] {
            let orbit = |t: f32| orbit(t, rise, high, set);
            let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
            assert!(near(orbit(rise + 1e-5), 0.) && near(orbit(high), PI / 2.) && near(orbit(set), PI));
            let advance = |t: f32| (orbit(t + step) - orbit(t)).rem_euclid(2. * PI);
            let mut pace = advance(1. - step / 2.);
            for minute in 0..1440 {
                let t = (minute as f32 + 0.5) * step;
                let a = orbit(t);
                let up = (t - rise).rem_euclid(1.) < (set - rise).rem_euclid(1.);
                assert_eq!(toward(a, 0.).y > 0., up, "t={t} a={a}");
                assert_eq!(direct(elevation(toward(a, 0.))) > 0., up, "t={t}");
                let next = advance(t);
                assert!(next > 0. && next < 0.1, "t={t} advance={next}");
                assert!((next - pace).abs() < 0.03 * next, "the pace jumps at t={t}: {pace} to {next}");
                pace = next;
            }
        }
        let advance = |t: f32| (orbit(t + step, SUNRISE, NOON, SUNSET) - orbit(t, SUNRISE, NOON, SUNSET)).rem_euclid(2. * PI);
        let (morning, afternoon, night) = (advance((SUNRISE + NOON) / 2.), advance((NOON + SUNSET) / 2.), advance((SUNSET + 1. + SUNRISE) / 2.));
        assert!(afternoon < morning && afternoon < night, "{morning} {afternoon} {night}");
        assert!((MOON_HIGH.rem_euclid(1.) - 0.75 / 24.).abs() < 1e-5, "the moon is as quick to rise and slow to set as the sun");
    }

    /// The fire burns only about the crossing, fullest with the sun on
    /// the horizon, and the stars are out only once it has died: neither
    /// by day.
    #[test]
    fn the_fire_burns_at_the_crossing_and_the_stars_follow_it() {
        let at = |degrees: f32| degrees.to_radians();
        assert_eq!((fire(at(40.)), fire(at(-20.))), (0., 0.));
        assert!(fire(at(0.)) > 0.9 && fire(at(2.)) > 0.9);
        assert!(fire(at(-6.)) < fire(at(-2.)) && fire(at(12.)) < fire(at(5.)));
        assert_eq!((starlit(at(5.)), starlit(at(-15.))), (0., 1.));
        assert!(starlit(at(-6.)) > 0. && starlit(at(-6.)) < 1.);
        for degrees in -20..40 {
            assert!(starlit(at(degrees as f32)) <= starlit(at(degrees as f32 - 1.)), "the lower the sun, the more stars");
        }
    }

    /// The sun's light is cast from no lower than its floor, on the sun's
    /// own bearing, and from the sun itself above that, with no step
    /// between: so a shadow is never longer than the floor makes it.
    #[test]
    fn the_light_is_cast_from_no_lower_than_its_floor() {
        for minute in 0..1440 {
            let sun = toward(orbit(minute as f32 / 1440., SUNRISE, NOON, SUNSET), 0.3);
            let cast = cast_from(sun);
            assert!((cast.length() - 1.).abs() < 1e-4);
            if elevation(sun) >= CAST_ABOVE {
                assert_eq!(cast, sun);
            } else {
                assert!((elevation(cast) - CAST_ABOVE).abs() < 1e-4, "minute {minute}");
                let (a, b) = (Vec2::new(sun.x, sun.z).normalize(), Vec2::new(cast.x, cast.z).normalize());
                assert!(a.dot(b) > 0.9999, "its bearing is the sun's");
            }
        }
        let at = toward(CAST_ABOVE, 0.);
        assert!((cast_from(toward(CAST_ABOVE - 1e-4, 0.)) - at).length() < 1e-3, "no step at the floor");
    }

    /// The deck catches the sun's light on the sun's side first, while
    /// the sun is still under the horizon, and whole by the time it is up.
    #[test]
    fn the_clouds_catch_the_sun_from_its_own_side_first() {
        let at = |degrees: f32| caught_from(degrees.to_radians());
        assert!(at(-10.) > 0.6, "nothing the deck draws is lit in the dark");
        assert!(at(-6.) < at(-10.) && at(-6.) > 0., "the sun's side is lit under the horizon, the camera's not yet");
        assert!((-9..=1).map(|d| at(d as f32)).is_sorted_by(|a, b| a >= b));
        assert!(at(1.) < -1., "and the whole deck with the sun up");
    }

    /// The sun's light and the sky's glow both turn within a band about
    /// the horizon: white and full clear above it, and the sky's red
    /// deepest just below, where the sun gives no direct light at all.
    #[test]
    fn the_reddening_keeps_to_the_horizon() {
        let (above, below) = (CLEAR_ABOVE + 1e-4, -GLOW_BELOW);
        assert_eq!(direct(above), 1.);
        assert_eq!(tint(direct(above)), Color::WHITE);
        assert_eq!(direct(0.), 0.);
        assert_eq!(direct(below), 0.);
        let glow = smoothstep(-GLOW_BELOW, CLEAR_ABOVE, below);
        assert_eq!(glow, 0., "the sky is reddest with the sun just below the horizon");
        assert!(smoothstep(-TWILIGHT_BELOW, CLEAR_ABOVE, below) > 0., "and still lit there");
        assert_eq!(smoothstep(-TWILIGHT_BELOW, CLEAR_ABOVE, -TWILIGHT_BELOW), 0., "and dark past twilight");
    }

    /// At the season's height the sun still sets across the sky from
    /// where it rose, each end swung from east and west by no more than
    /// the season's swing.
    #[test]
    fn the_sun_sets_across_the_sky_from_its_rise() {
        let lean = tan(SEASON_SWING);
        let (rise, set) = (toward(0., lean), toward(PI, lean));
        assert!(rise.x > 0. && set.x < 0., "rises in the east, sets in the west");
        assert!(rise.angle_between(set) >= PI - 2. * SEASON_SWING - 1e-4, "{}", rise.angle_between(set).to_degrees());
    }

    /// A level begins a cell of the finer one inside the finer one's edge,
    /// with the morph strip inside that edge and complete over the same
    /// cell, so every finer triangle reaching the edge has its vertices on
    /// the coarser surface and that surface under it. The finest level begins at the player and the
    /// outermost band ends at the horizon, morphing nowhere.
    #[test]
    fn level_cut_meets_the_finer_level_at_its_edge() {
        use common_bevy::summary::{compute_active_bands, summary_outer_radius_wu, transition_wu};
        let bands = compute_active_bands(25_000.0);
        let (edges, target) = (HashMap::new(), Vec2::ZERO);
        for pair in bands.windows(2) {
            let (fine, coarse) = (&pair[0], &pair[1]);
            let f = level_cut(fine.r, &bands, &edges, target);
            let c = level_cut(coarse.r, &bands, &edges, target);
            assert_eq!(f.outer, fine.outer_wu);
            assert!((f.fade - transition_wu(fine.r)).abs() < 0.01);
            assert!(f.fade < f.outer - f.inner);
            assert_eq!(f.settle, summary_outer_radius_wu(fine.r));
            assert!(f.settle < f.fade, "r={} settles before its strip begins", fine.r);
            assert_eq!(c.inner, f.outer - f.settle, "r={} begins under r={}'s last cell", coarse.r, fine.r);
        }
        assert_eq!(level_cut(bands[0].r, &bands, &edges, target).inner, 0.0);
        let last = level_cut(bands.last().unwrap().r, &bands, &edges, target);
        assert_eq!((last.outer, last.fade, last.settle), (f32::MAX, 0.0, 0.0));
    }

    /// The cut as the frame computes it at a fresh spawn: no edges placed,
    /// nothing drawn. The finest level shows from the player out to its
    /// cut, centred on the player.
    #[test]
    fn fresh_spawn_cut_shows_the_finest_level_around_the_player() {
        let origin = Vec3::new(5000.0, 12.0, -3000.0);
        let bands = horizon_bands(0.0);
        let mut edges = HashMap::new();
        advance_edges(&mut edges, &bands, origin.xz(), 0.0, &SummaryMeshes::default());
        let c = level_cut(0, &bands, &edges, origin.xz());
        assert_eq!(c.inner_center, origin.xz());
        assert_eq!(c.outer_center, origin.xz());
        assert_eq!(c.inner, 0.0);
        assert!(c.fade > 0.0 && c.fade < c.outer);
        let c1 = level_cut(1, &bands, &edges, origin.xz());
        assert_eq!(c1.inner_center, origin.xz());
        assert_eq!(c1.inner, c.outer - c.settle);
    }

    /// An edge's circle is centred where the edge is, on both the level
    /// leaving across it and the level arriving; a level's two circles can
    /// have different centres.
    #[test]
    fn level_cut_centres_each_circle_on_its_edge() {
        use common_bevy::summary::compute_active_bands;
        let bands = compute_active_bands(25_000.0);
        let target = Vec2::new(100.0, 50.0);
        let mut edges = HashMap::new();
        edges.insert(bands[1].r, Vec2::new(90.0, 50.0));
        let fine = level_cut(bands[1].r, &bands, &edges, target);
        let coarse = level_cut(bands[2].r, &bands, &edges, target);
        assert_eq!(fine.inner_center, target, "an edge not yet placed sits on the player");
        assert_eq!(fine.outer_center, Vec2::new(90.0, 50.0));
        assert_eq!(coarse.inner_center, fine.outer_center, "the two levels share the edge's circle");
        assert_eq!(coarse.outer_center, target);
    }

    /// The tiles' edge moves toward the player only where the tiles are
    /// drawn around its next position, and only as far as the player's
    /// step takes it.
    #[test]
    fn edge_advances_only_where_the_tiles_are_drawn() {
        use common_bevy::summary::compute_active_bands;
        let bands = compute_active_bands(25_000.0);
        let fine = bands[0].r;
        let radius = bands[0].outer_wu;
        let mut meshes = SummaryMeshes::default();
        let target = Vec2::new(40.0, 0.0);
        let mut edges = HashMap::new();
        edges.insert(fine, Vec2::ZERO);

        // Nothing drawn: the edge holds.
        advance_edges(&mut edges, &bands, target, 10.0, &meshes);
        assert_eq!(edges[&fine], Vec2::ZERO);

        // Every region of the tiles the circle could touch is drawn: the
        // edge steps toward the player, part of the way.
        let region_lat = common_bevy::summary::mesh_region_lattice();
        // Sampled finer than a mesh region, out to twice the circle's
        // radius so the circle keeps its margin wherever it moves.
        let step = 3.0;
        let reach = (radius * 2.0 / step).ceil() as i32;
        for r in [fine] {
            let lat = common_bevy::summary::summary_lattice(r);
            for x in -reach..=reach {
                for z in -reach..=reach {
                    let p = Vec2::new(x as f32, z as f32) * step;
                    let (sq, sr) = lat.cell_at(p);
                    let (mn, mm) = region_lat.cell_id(sq, sr);
                    let key = common_bevy::summary_mesh::MeshRegionKey { r, mn, mm };
                    meshes.states.entry(key).or_insert_with(|| SummaryMeshState {
                        task: None,
                        entity: Some(Entity::from_raw_u32(1).unwrap()),
                        mesh_handle: None,
                        tri_count: 0,
                        bytes: 0,
                        asked: std::time::Instant::now(),
                        cover: Vec::new(),
                        models_spawned: false,
                        waiting: false,
                        tiles_loaded: true,
                        stale: false,
                        epoch: 0,
                    });
                }
            }
        }
        assert!(edge_is_drawn(Vec2::ZERO, radius, &meshes));
        // The player stands: so does the edge, however far behind.
        advance_edges(&mut edges, &bands, target, 0.0, &meshes);
        assert_eq!(edges[&fine], Vec2::ZERO);
        advance_edges(&mut edges, &bands, target, 10.0, &meshes);
        let moved = edges[&fine];
        assert!(moved.x > 0.0 && moved.x < target.x, "closed partway: {moved:?}");

        // The regions ahead of the circle gone: the edge holds again.
        for (key, state) in meshes.states.iter_mut() {
            if region_center_world(key).0 > radius / 2.0 {
                state.entity = None;
            }
        }
        advance_edges(&mut edges, &bands, target, 10.0, &meshes);
        assert_eq!(edges[&fine], moved);

        // Left too far behind, it snaps to the player whatever is drawn.
        let far = Vec2::new(radius, 0.0);
        advance_edges(&mut edges, &bands, far, 10.0, &meshes);
        assert_eq!(edges[&fine], far);
    }

    /// A region whose build found no data is retried once data has arrived
    /// since that build was dispatched, however many runs later, and not
    /// before: neither a build in flight nor a spent budget loses the data.
    #[test]
    fn a_waiting_region_is_retried_once_data_has_arrived_since_its_build() {
        let mut state = SummaryMeshState {
            task: None,
            entity: None,
            mesh_handle: None,
            tri_count: 0,
            bytes: 0,
            asked: std::time::Instant::now(),
            cover: Vec::new(),
            models_spawned: false,
            waiting: true,
            tiles_loaded: true,
            stale: false,
            epoch: 3,
        };
        assert!(!state.wants_build(3, true), "nothing new to build from");
        assert!(state.wants_build(4, true), "data arrived after the build was dispatched");
        assert!(state.wants_build(7, true), "and stays wanted until a build is dispatched");

        state.waiting = false;
        assert!(state.wants_build(3, true), "a fresh region builds at any epoch");

        state.entity = Some(Entity::from_raw_u32(1).unwrap());
        assert!(!state.wants_build(9, true), "a built region is final");

        // Built from the summaries before its tiles arrived, it stands no
        // trees: it is built once more when they are all there, and once.
        state.tiles_loaded = false;
        assert!(!state.wants_build(9, false), "the tiles are still coming");
        assert!(state.wants_build(9, true), "the tiles are all there");
        state.tiles_loaded = true;
        assert!(!state.wants_build(10, true), "and it is final again");

        // A tile under it changed: built once more, whatever the epoch.
        state.stale = true;
        assert!(state.wants_build(10, true), "a changed tile rebuilds its region");
    }

    /// A region a tile of which changes while it is being built is built again
    /// as soon as that is done, though nothing has changed since; and no other
    /// is.
    #[test]
    fn a_change_that_comes_while_its_region_is_built_is_built_too() {
        use common_bevy::chunk::{calculate_visible_chunks, ChunkId, FIXED_STREAM_RADIUS};
        let pool = bevy::tasks::AsyncComputeTaskPool::get_or_init(Default::default);
        let map = common_bevy::resources::map::Map::new(qrz::Map::new(1.0, 0.8));
        let mut app = App::new();
        app.insert_resource(map.clone()).insert_resource(LoadedChunks { chunks: calculate_visible_chunks(ChunkId(0, 0), FIXED_STREAM_RADIUS).into_iter().collect() });
        app.init_resource::<SummaryMeshes>().init_resource::<crate::systems::places::Places>().init_resource::<crate::systems::far::Solved>();
        app.init_resource::<crate::resources::Metrics>().init_resource::<crate::resources::EdgeCenters>().init_resource::<crate::resources::RenderOrigin>();
        app.add_systems(Update, dispatch_summary_tasks);
        app.world_mut().spawn((Transform::default(), crate::components::Viewed));
        let building = |app: &App| app.world().resource::<SummaryMeshes>().states.iter().filter(|(_, state)| state.task.is_some()).map(|(&key, _)| key).collect::<Vec<_>>();
        let done = |app: &mut App| {
            for state in app.world_mut().resource_mut::<SummaryMeshes>().states.values_mut().filter(|state| state.task.is_some()) {
                (state.task, state.entity) = (None, Entity::from_raw_u32(1));
            }
        };
        app.update();
        while !building(&app).is_empty() {
            done(&mut app);
            app.update();
        }

        let key = *app.world().resource::<SummaryMeshes>().states.keys().next().expect("a region about the player");
        let mut meshes = app.world_mut().resource_mut::<SummaryMeshes>();
        let state = meshes.states.get_mut(&key).unwrap();
        (state.task, state.stale) = (Some(pool.spawn(std::future::pending())), true);
        map.force_changed();
        app.update();
        assert!(app.world().resource::<SummaryMeshes>().states[&key].stale, "it is being built from what was there before");
        done(&mut app);
        app.update();
        assert_eq!(building(&app), vec![key]);
        assert!(!app.world().resource::<SummaryMeshes>().states[&key].stale);
        done(&mut app);
        app.update();
        assert!(building(&app).is_empty(), "and once");
    }

    /// Every ground point the tiles' cut lets show lies within a region
    /// the tiles' band asks for, once the chunks round the player have
    /// come.
    #[test]
    fn the_tiles_band_is_covered_by_its_regions() {
        use common_bevy::chunk::{calculate_visible_chunks, ChunkId, FIXED_STREAM_APOTHEM_WU, FIXED_STREAM_RADIUS};
        use common_bevy::summary::{compute_active_bands, mesh_region_extent_wu};

        // Chunks loaded exactly as the game does (hexagonal coverage: the
        // boundary is its inscribed circle).
        let loaded: std::collections::HashSet<ChunkId> = calculate_visible_chunks(ChunkId(0, 0), FIXED_STREAM_RADIUS).into_iter().collect();
        let needed = compute_band_regions(Vec2::ZERO, &loaded, 0.0, FIXED_STREAM_APOTHEM_WU);
        let bands = compute_active_bands(common_bevy::summary::reach_wu());
        let band = &bands[0];
        let circum = mesh_region_extent_wu(band.r) / 3.0_f32.sqrt();
        for az in (0..360).step_by(5) {
            let azr = (az as f32).to_radians();
            let mut d = 2.0;
            while d < band.outer_wu {
                let (px, pz) = (d * azr.cos(), d * azr.sin());
                let covered = needed.iter().any(|k| {
                    let (kx, kz) = region_center_world(k);
                    (kx - px).powi(2) + (kz - pz).powi(2) <= circum * circum
                });
                assert!(covered, "uncovered ground at d={d:.1} az={az}");
                d += 7.0;
            }
        }
    }
}
