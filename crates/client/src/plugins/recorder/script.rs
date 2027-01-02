//! The shot script the recorder reads: JSON, one file per film.
//!
//! A shot puts the player on a tile facing a bearing, waits for the world
//! there to have arrived, then records `seconds` of frames while the camera
//! runs its path, the world's clock its keys and the player its keys.
//! A shot of zero seconds is a still, saved as a PNG.

use std::path::PathBuf;

use bevy::prelude::*;
use common_bevy::components::entity_type::actor::ActorIdentity;
use serde::Deserialize;

use crate::plugins::diagnostics::WeatherHold;

#[derive(Deserialize, Debug)]
pub struct Script {
    /// Frames per second of the recorded video, and of the game while it
    /// records: each frame steps the game exactly `1 / fps`.
    pub fps: u32,
    /// The window's physical size while recording, and the video's.
    pub size: [u32; 2],
    /// Directory the videos and stills are written to, one file per shot.
    pub out: PathBuf,
    /// Record only the shots of these names, when given.
    #[serde(default)]
    pub only: Option<Vec<String>>,
    /// Quit the client once the last shot is written.
    #[serde(default)]
    pub exit: bool,
    /// Whether the interface is in the picture, as a player has it. Without it
    /// a shot shows the world alone, but for a viewed fighter's own.
    #[serde(default)]
    pub interface: bool,
    /// The weather every shot is held in, as the console holds it; the
    /// forecast when not given.
    #[serde(default)]
    pub weather: WeatherHold,
    /// Once the last shot is written, every tile the client holds written
    /// here, a line `q r z water` each, water `-` where dry.
    #[serde(default)]
    pub dump: Option<PathBuf>,
    pub shots: Vec<Shot>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Shot {
    pub name: String,
    /// The tile, `[q, r]`, the player is put on.
    pub at: [i32; 2],
    /// The bearing the player turns to before the shot, in degrees
    /// clockwise from north. The server streams the far view about it.
    pub face: f32,
    pub seconds: f32,
    /// Real seconds the world is given after it has settled before the
    /// shot rolls, for what arrives after the terrain: trees, far regions.
    #[serde(default = "default_settle")]
    pub settle: f32,
    /// Whether the player is out of the picture, and out of every
    /// creature's sight and reach: until the first shot of the script that
    /// shows it, which it stays in the world from. Its bearing is not turned to.
    #[serde(default)]
    pub hide_player: bool,
    /// The world's clock: `[t, hours]` keys, hours counted from the start
    /// of the year, held linear between keys.
    pub clock: Vec<[f64; 2]>,
    #[serde(default)]
    pub camera: CameraPath,
    /// Keys the player presses: `[t, "hold" | "release" | "tap", key]`.
    #[serde(default)]
    pub input: Vec<(f32, Press, String)>,
    /// A fight staged ahead of the player; the shot rolls once its first
    /// fighter is in view.
    #[serde(default)]
    pub stage: Option<Stage>,
}

/// A fight the recorder stages as a shot rolls: `size` of `west` at `level`
/// against `b_size` of `east` at `b_level`, the second team's as the
/// first's unless given, as the balance arena sets them out.
#[derive(Deserialize, Debug, Clone, Copy)]
pub struct Stage {
    pub west: Creature,
    pub east: Creature,
    #[serde(default = "default_level")]
    pub level: u8,
    #[serde(default)]
    pub b_level: Option<u8>,
    #[serde(default = "default_size")]
    pub size: u8,
    #[serde(default)]
    pub b_size: Option<u8>,
    /// The team whose fighter the view follows while the shot rolls: the
    /// gameplay camera, the skill bar and the resource bars are its,
    /// as a player's are theirs. Where both teams are one archetype, the
    /// nearer of them.
    #[serde(default)]
    pub view: Option<Team>,
}

/// A creature a script names: an archetype or an animal, by its name in
/// code.
#[derive(Deserialize, Debug, Clone, Copy)]
#[serde(untagged)]
pub enum Creature {
    Archetype(common_bevy::archetype::EnemyArchetype),
    Animal(common_bevy::animal::Animal),
}

impl From<Creature> for ActorIdentity {
    fn from(creature: Creature) -> Self {
        match creature {
            Creature::Archetype(archetype) => ActorIdentity::Npc(archetype),
            Creature::Animal(animal) => ActorIdentity::Animal(animal),
        }
    }
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Team {
    West,
    East,
}

impl Stage {
    /// The team the shot stages first, and views when it views one: the
    /// viewed, or the west. Its kind, level and size.
    pub fn party(&self) -> (ActorIdentity, u8, u8) {
        self.team(self.view.unwrap_or(Team::West))
    }

    /// The other team, staged to engage the party's fighter.
    pub fn opposition(&self) -> (ActorIdentity, u8, u8) {
        self.team(match self.view.unwrap_or(Team::West) {
            Team::West => Team::East,
            Team::East => Team::West,
        })
    }

    fn team(&self, team: Team) -> (ActorIdentity, u8, u8) {
        match team {
            Team::West => (self.west.into(), self.level, self.size),
            Team::East => (self.east.into(), self.b_level.unwrap_or(self.level), self.b_size.unwrap_or(self.size)),
        }
    }
}

fn default_level() -> u8 {
    10
}

fn default_size() -> u8 {
    1
}

fn default_settle() -> f32 {
    4.0
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Press {
    Hold,
    Release,
    Tap,
}

/// Where the camera is through a shot.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum CameraPath {
    /// The gameplay camera, as a player sees it.
    #[default]
    Follow,
    /// A path through keys, each a place and a point looked at, in world
    /// units from the anchor: x east, y up, z south.
    Path {
        #[serde(default)]
        anchor: Anchor,
        /// Ease in at the first key and out at the last; otherwise the
        /// path leaves and arrives moving.
        #[serde(default)]
        ease: bool,
        keys: Vec<CameraKey>,
        /// When given, the gameplay camera takes over from the path at
        /// this time, blended in over `blend` seconds; it follows the
        /// player throughout, so it is where play would have it.
        #[serde(default)]
        follow_at: Option<f32>,
        #[serde(default = "default_blend")]
        blend: f32,
    },
}

fn default_blend() -> f32 {
    1.5
}

/// How far the gameplay camera has taken over from a path at time `t`:
/// none before `follow_at`, all of it `blend` seconds after, eased in and
/// out between.
pub fn handover(follow_at: Option<f32>, blend: f32, t: f32) -> f32 {
    let Some(at) = follow_at else { return 0.0 };
    let s = ((t - at) / blend.max(1e-3)).clamp(0.0, 1.0);
    s * s * (3.0 - 2.0 * s)
}

/// What a camera path is measured from.
#[derive(Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Anchor {
    /// The player's feet where the shot rolled.
    #[default]
    Start,
    /// The player's feet as they move.
    Player,
    /// The player's feet as they move, turned with the heading: -z is the
    /// way the player faces and x its right hand.
    Heading,
    /// The feet of the fighter the shot staged, as it moves, and where it
    /// fell once it is gone. A shot without a stage has no fighter and
    /// holds at the player's feet.
    Fighter,
}

#[derive(Deserialize, Debug, Clone, Copy)]
pub struct CameraKey {
    pub t: f32,
    pub from: [f32; 3],
    pub look: [f32; 3],
    /// Vertical field of view, in degrees.
    pub fov: f32,
}

/// The camera at time `t` of a path: where it stands, the point it looks
/// at, and its vertical field of view in radians. A cubic through the keys
/// with Catmull-Rom tangents over their times, so it passes through each
/// key and its speed is continuous across them; before the first key and
/// after the last it holds.
pub fn camera_at(keys: &[CameraKey], ease: bool, t: f32) -> (Vec3, Vec3, f32) {
    let from: Vec<Vec3> = keys.iter().map(|k| Vec3::from(k.from)).collect();
    let look: Vec<Vec3> = keys.iter().map(|k| Vec3::from(k.look)).collect();
    let fov: Vec<Vec3> = keys.iter().map(|k| Vec3::splat(k.fov.to_radians())).collect();
    let times: Vec<f32> = keys.iter().map(|k| k.t).collect();
    (
        spline(&times, &from, ease, t),
        spline(&times, &look, ease, t),
        spline(&times, &fov, ease, t).x,
    )
}

/// Cubic Hermite through `points` at `times`. Inner tangents span the
/// neighbours; the ends' are zero when easing, else one-sided.
fn spline(times: &[f32], points: &[Vec3], ease: bool, t: f32) -> Vec3 {
    let n = points.len();
    assert!(n > 0 && times.len() == n, "a path needs keys");
    if n == 1 || t <= times[0] {
        return points[0];
    }
    if t >= times[n - 1] {
        return points[n - 1];
    }
    let tangent = |i: usize| -> Vec3 {
        if i == 0 {
            if ease { Vec3::ZERO } else { (points[1] - points[0]) / (times[1] - times[0]) }
        } else if i == n - 1 {
            if ease { Vec3::ZERO } else { (points[i] - points[i - 1]) / (times[i] - times[i - 1]) }
        } else {
            (points[i + 1] - points[i - 1]) / (times[i + 1] - times[i - 1])
        }
    };
    let i = times.windows(2).position(|w| t < w[1]).unwrap_or(n - 2);
    let span = times[i + 1] - times[i];
    let s = (t - times[i]) / span;
    let (s2, s3) = (s * s, s * s * s);
    let h00 = 2.0 * s3 - 3.0 * s2 + 1.0;
    let h10 = s3 - 2.0 * s2 + s;
    let h01 = -2.0 * s3 + 3.0 * s2;
    let h11 = s3 - s2;
    points[i] * h00 + tangent(i) * (h10 * span) + points[i + 1] * h01 + tangent(i + 1) * (h11 * span)
}

/// The world's clock at time `t`, in hours from the start of the year:
/// linear between keys, held outside them.
pub fn clock_at(keys: &[[f64; 2]], t: f32) -> f64 {
    let t = t as f64;
    let first = keys.first().expect("a shot needs a clock");
    if t <= first[0] {
        return first[1];
    }
    for w in keys.windows(2) {
        if t < w[1][0] {
            let s = (t - w[0][0]) / (w[1][0] - w[0][0]);
            return w[0][1] + (w[1][1] - w[0][1]) * s;
        }
    }
    keys.last().unwrap()[1]
}

/// The key a script names, by Bevy's name for it.
pub fn key_code(name: &str) -> Option<KeyCode> {
    Some(match name {
        "ArrowUp" => KeyCode::ArrowUp,
        "ArrowDown" => KeyCode::ArrowDown,
        "ArrowLeft" => KeyCode::ArrowLeft,
        "ArrowRight" => KeyCode::ArrowRight,
        "AltRight" => KeyCode::AltRight,
        "KeyB" => KeyCode::KeyB,
        "KeyG" => KeyCode::KeyG,
        "KeyI" => KeyCode::KeyI,
        "KeyM" => KeyCode::KeyM,
        "KeyP" => KeyCode::KeyP,
        "KeyT" => KeyCode::KeyT,
        "Slash" => KeyCode::Slash,
        "Enter" => KeyCode::Enter,
        "Escape" => KeyCode::Escape,
        "Tab" => KeyCode::Tab,
        "Numpad0" => KeyCode::Numpad0,
        "Numpad1" => KeyCode::Numpad1,
        "Numpad2" => KeyCode::Numpad2,
        "Numpad3" => KeyCode::Numpad3,
        "Numpad4" => KeyCode::Numpad4,
        "Numpad5" => KeyCode::Numpad5,
        "Numpad6" => KeyCode::Numpad6,
        "Numpad7" => KeyCode::Numpad7,
        "Numpad8" => KeyCode::Numpad8,
        "Numpad9" => KeyCode::Numpad9,
        "NumpadAdd" => KeyCode::NumpadAdd,
        "NumpadSubtract" => KeyCode::NumpadSubtract,
        "NumpadEnter" => KeyCode::NumpadEnter,
        "NumpadMultiply" => KeyCode::NumpadMultiply,
        "NumpadDivide" => KeyCode::NumpadDivide,
        "NumpadDecimal" => KeyCode::NumpadDecimal,
        "ShiftLeft" => KeyCode::ShiftLeft,
        "ShiftRight" => KeyCode::ShiftRight,
        "Space" => KeyCode::Space,
        "KeyQ" => KeyCode::KeyQ,
        "KeyV" => KeyCode::KeyV,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(t: f32, x: f32) -> CameraKey {
        CameraKey { t, from: [x, 0.0, 0.0], look: [x, 0.0, -1.0], fov: 30.0 }
    }

    /// The path passes through every key and holds beyond the ends.
    #[test]
    fn the_path_passes_through_its_keys() {
        let keys = [key(0.0, 0.0), key(2.0, 10.0), key(5.0, 4.0)];
        for ease in [false, true] {
            for k in &keys {
                let (from, _, fov) = camera_at(&keys, ease, k.t);
                assert!((from.x - k.from[0]).abs() < 1e-4, "{ease} at {}: {from}", k.t);
                assert!((fov - 30_f32.to_radians()).abs() < 1e-6);
            }
            assert_eq!(camera_at(&keys, ease, -1.0).0.x, 0.0);
            assert_eq!(camera_at(&keys, ease, 9.0).0.x, 4.0);
        }
    }

    /// No jump anywhere along the path: small steps in time move the
    /// camera by small steps, across keys as much as between them.
    #[test]
    fn the_path_is_continuous() {
        let keys = [key(0.0, 0.0), key(1.0, 10.0), key(3.0, -5.0), key(4.0, 0.0)];
        let dt = 1.0 / 240.0;
        let mut last = camera_at(&keys, false, 0.0).0;
        let mut t = dt;
        while t <= 4.0 {
            let here = camera_at(&keys, false, t).0;
            assert!(here.distance(last) < 0.5, "jump at {t}: {last} -> {here}");
            last = here;
            t += dt;
        }
    }

    /// Eased, the path starts and ends at rest; not eased, it is already
    /// moving at its first key.
    #[test]
    fn easing_starts_and_ends_at_rest() {
        let keys = [key(0.0, 0.0), key(4.0, 10.0)];
        let early = |ease| camera_at(&keys, ease, 0.01).0.x;
        assert!(early(true) < early(false) / 10.0, "{} vs {}", early(true), early(false));
    }

    /// The gameplay camera takes over only once its time comes, all of it
    /// by the end of the blend, never going back; without a time, never.
    #[test]
    fn the_gameplay_camera_takes_over_across_the_blend() {
        assert_eq!(handover(None, 1.5, 9.0), 0.0);
        assert_eq!(handover(Some(4.0), 1.5, 3.9), 0.0);
        assert_eq!(handover(Some(4.0), 1.5, 5.5), 1.0);
        let mut last = 0.0;
        for i in 0..=30 {
            let s = handover(Some(4.0), 1.5, 4.0 + i as f32 * 0.05);
            assert!(s >= last && (0.0..=1.0).contains(&s), "{s} after {last}");
            last = s;
        }
    }

    /// The clock runs linear between keys, across midnight as much as
    /// within a day, and holds outside them.
    #[test]
    fn the_clock_runs_between_its_keys() {
        let keys = [[0.0, 20.0], [10.0, 30.0]];
        assert_eq!(clock_at(&keys, -1.0), 20.0);
        assert!((clock_at(&keys, 5.0) - 25.0).abs() < 1e-9);
        assert_eq!(clock_at(&keys, 11.0), 30.0);
    }

    #[test]
    fn a_script_reads_from_json() {
        let text = r#"{
            "fps": 30, "size": [1920, 1080], "out": "proofs/teaser",
            "shots": [
                { "name": "vista", "at": [10, -4], "face": 90, "seconds": 6,
                  "clock": [[0, 6.5], [6, 7.0]],
                  "camera": { "kind": "path", "ease": true, "keys": [
                      { "t": 0, "from": [0, 40, 60], "look": [0, 10, -200], "fov": 35 },
                      { "t": 6, "from": [0, 80, 60], "look": [0, 10, -200], "fov": 35 } ] } },
                { "name": "chop", "at": [1, 2], "face": 0, "seconds": 10,
                  "clock": [[0, 14]], "input": [[1.0, "tap", "KeyG"]] },
                { "name": "fight", "at": [0, 0], "face": 0, "seconds": 45,
                  "clock": [[0, 12]], "stage": { "west": "Juggernaut", "east": "Goat", "b_level": 6, "b_size": 2, "view": "east" } }
            ] }"#;
        let script: Script = serde_json::from_str(text).expect("parses");
        assert_eq!(script.shots.len(), 3);
        assert!(matches!(script.shots[0].camera, CameraPath::Path { ease: true, .. }));
        assert!(matches!(script.shots[1].camera, CameraPath::Follow));
        assert_eq!(script.shots[1].input[0].1, Press::Tap);
        assert!(key_code(&script.shots[1].input[0].2).is_some());
        let stage = script.shots[2].stage.expect("a staged fight");
        assert_eq!((stage.level, stage.size), (10, 1), "a level-10 one by default");
        assert_eq!((stage.b_level, stage.b_size), (Some(6), Some(2)));
        assert_eq!(stage.party(), (ActorIdentity::Animal(common_bevy::animal::Animal::Goat), 6, 2), "the viewed team comes first");
        assert_eq!(stage.opposition(), (ActorIdentity::Npc(common_bevy::archetype::EnemyArchetype::Juggernaut), 10, 1));
        assert!(script.shots[0].stage.is_none());
    }
}
