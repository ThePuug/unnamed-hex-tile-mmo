use bevy::prelude::*;
use common_bevy::moment::Moment;

/// The entity is sliding to `destination` under an ability (a lunge, a
/// knockback, a flank's circle). While present nothing else moves what is
/// drawn, the tile that reaches the destination re-anchors the position
/// there, and the slide ends when its time is up — the server sends that
/// tile with the slide, so it cannot be what ends it.
#[derive(Component, Clone, Copy, Debug)]
pub struct Displacing {
    /// Standing-height tile the slide ends on.
    pub destination: qrz::Qrz,
    /// The moment the slide ends at, on the client's clock.
    pub ends_at: Moment,
    /// The tile a slide round a target circles, facing the way it goes;
    /// any other slide keeps the heading it has.
    pub around: Option<qrz::Qrz>,
}

/// The directional light that is the sun.
#[derive(Debug, Default, Component)]
pub struct Sun();

/// The directional light that is the moon.
#[derive(Debug, Default, Component)]
pub struct Moon();

#[derive(Clone, Component, Copy)]
#[relationship(relationship_target = AnimatedBy)]
pub struct Animates(pub Entity);

#[derive(Clone, Component, Copy, Deref)]
#[relationship_target(relationship = Animates)]
pub struct AnimatedBy(Entity);

#[derive(Component)]
pub enum Info {
    Time,
}

/// The actor the view follows: the camera, the skill bar and the
/// resource bars read it. The local player, unless a recording views a
/// fighter it staged.
#[derive(Component)]
pub struct Viewed;

/// A UI root showing the viewed actor's fight, which a recording that views
/// a fighter keeps on screen.
#[derive(Component)]
pub struct ViewHud;

/// A number or a word risen from an actor: a UI node held over the point
/// it stands at.
#[derive(Component)]
pub struct FloatingText {
    pub spawn_time: Moment,
    /// How long it stays, in seconds
    pub lifetime: f32,
    /// Where it stands, rendered: a rebase shifts it with the rest
    /// (`resources::rebase_origin`)
    pub at: bevy::math::Vec3,
    /// How fast it rises, in world units a second
    pub velocity: f32,
}

/// The health bar drawn over a target in the world, its lane's
/// (`systems::target_frame::Lane`): the fill it shows now, which eases
/// toward the target's health.
#[derive(Component)]
pub struct WorldBar {
    /// Fill shown, 0.0 to 1.0
    pub current_fill: f32,
}

/// The part of a [`WorldBar`] whose width is its fill
#[derive(Component)]
pub struct WorldBarFill;

/// A bar showing a skill under way, its name and how far through it
/// stands: over the actor it names, or with none the viewed actor's own,
/// above its skill bar.
#[derive(Component)]
pub struct ActivationBar(pub Option<Entity>);

/// The part of an [`ActivationBar`] whose width is how far through the
/// skill stands
#[derive(Component)]
pub struct ActivationFill;

/// The part of an [`ActivationBar`] that names the skill
#[derive(Component)]
pub struct ActivationName;

/// An actor fallen, lying as it fell since `death_time` on the client's
/// clock: the local player until it stands again, any other until it is
/// despawned (`systems::fallen`).
#[derive(Component)]
pub struct DeathMarker {
    pub death_time: Moment,
}

/// How a remote entity goes on: which way against its heading, None for one
/// that stands, whether at a sprint, what it was told since, and the fixed time
/// not yet attributed to it.
#[derive(Component, Debug, Default)]
pub struct RemoteMotion {
    pub course: Option<common_bevy::components::heading::Course>,
    pub sprints: bool,
    pub carry: common::mount::Carry,
    pub told: Option<Told>,
    pub residual_us: u32,
}

/// Where a movement intent has a remote entity, which it comes to over the
/// server's tick after: the intent tells what the last one did, and an entity
/// put there at once would leap as it sets off and be drawn back as it stops.
/// Until then it goes on as it went, and is drawn off that by as much more
/// each moment as has it there in the end.
#[derive(Clone, Copy, Debug)]
pub struct Told {
    pub position: common_bevy::components::position::Position,
    pub course: Option<common_bevy::components::heading::Course>,
    pub sprints: bool,
    pub carry: common::mount::Carry,
    pub airtime: common_bevy::components::Air,
    /// Milliseconds until it is there
    pub left_ms: u16,
    /// How far it was drawn off where it went as it was told, and how far off
    /// where it would have gone by itself it comes to be: none until its next step
    /// works that out
    pub from: Vec3,
    pub to: Option<Vec3>,
}

impl Told {
    /// How far it is drawn now off where it goes by itself
    pub fn off(&self) -> Vec3 {
        let left = self.left_ms as f32 / common_bevy::systems::movement::SERVER_TICK_MS as f32;
        self.from * left + self.to.unwrap_or(Vec3::ZERO) * (1.0 - left)
    }
}

/// The bearing an actor's trunk lies along where it is drawn, in radians
/// clockwise from north, as the physics has it (`movement::trailed`): the
/// local player's as predicted, any other's as simulated, and None until
/// either has run. The server sends none for others, since a trunk comes to
/// lie the same from any start.
#[derive(Clone, Component, Copy, Debug, Default)]
pub struct Lies(pub Option<f32>);

/// How far off its place an actor is drawn, to be clear of rock
/// (`movement::room`), and where its place was as it was last drawn.
#[derive(Clone, Component, Copy, Debug, Default)]
pub struct Clear {
    pub out: Vec2,
    was: Vec3,
}

/// How fast it comes clear of rock, in world units a second, beside what it
/// goes meanwhile: let down from an edge it is clear of the wall under that
/// in less than it falls the least drop past a walk.
const COMES_CLEAR: f32 = 1.5;

impl Clear {
    /// Comes to `wanted` over `dt` seconds, with its place now at `at`: at
    /// once by as far as that has gone, so walked into rock it is never drawn
    /// in it, and else at [`COMES_CLEAR`]. What it needs no more it lets go of
    /// at that alone, however far it goes: by as far, it would be drawn
    /// standing as it walks away, until its place had caught up.
    pub fn come(&mut self, wanted: Vec2, at: Vec3, dt: f32) -> Vec2 {
        let drift = COMES_CLEAR * dt;
        let most = at.xz().distance(self.was.xz()) + drift;
        let way = self.out.normalize_or_zero();
        let short = (wanted - self.out).dot(way);
        let step = wanted - self.out - way * (short + drift).min(0.0);
        self.out += step.clamp_length_max(most);
        self.was = at;
        self.out
    }
}

#[cfg(test)]
mod clear_tests {
    use super::*;

    /// Walked into it is clear at once, as far as it has walked; let down
    /// beside rock it comes clear in a while, and stays.
    #[test]
    fn a_body_comes_clear_as_it_goes_and_drifts_as_it_stands() {
        let mut clear = Clear::default();
        assert_eq!(clear.come(Vec2::X * 0.2, Vec3::X * 0.2, 0.0), Vec2::X * 0.2);
        let mut still = Clear::default();
        let steps: Vec<f32> = (0..30).map(|_| still.come(Vec2::X * 0.3, Vec3::ZERO, 1.0 / 60.0).x).collect();
        assert!(steps[0] < 0.05 && steps.windows(2).all(|two| two[0] <= two[1]) && steps[29] == 0.3, "{steps:?}");
    }

    /// Walking away from rock it is drawn going from the first, near as fast
    /// as it goes, and in its place soon after.
    #[test]
    fn a_body_walking_away_is_drawn_going() {
        const PACE: f32 = 7.5 / 60.0;
        let mut clear = Clear::default();
        clear.come(Vec2::X * 0.3, Vec3::X * 0.3, 0.0);
        let drawn: Vec<f32> = (0..30).map(|n| {
            let gone = n as f32 * PACE;
            0.3 + gone + clear.come(Vec2::X * (0.3 - gone).max(0.0), Vec3::X * (0.3 + gone), 1.0 / 60.0).x
        }).collect();
        assert!(drawn.windows(2).all(|two| two[1] - two[0] > 0.75 * PACE), "{drawn:?}");
        assert!((drawn[29] - (0.3 + 29.0 * PACE)).abs() < 1e-4, "{drawn:?}");
    }
}
