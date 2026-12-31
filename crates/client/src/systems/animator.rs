//! Which of an actor's clips plays: the walk, the jog or the run while it
//! moves, whichever its pace keeps the feet on the ground at, the idle while it
//! stands, the swim and the tread for each afloat, a one-shot over either as the server says it began a skill
//! or swung, held until the one-shot ends, and the jump in three parts
//! while the physics carries the actor through the air. A one-shot that
//! declares its strike is played against the server's clock, so the blow
//! is drawn as the activation ends (`Swing`).

use std::{ collections::HashMap, time::Duration };

use bevy::{ animation::ActiveAnimation, gltf::GltfNode, prelude::* };
use serde::Deserialize;

use crate::{components::*, systems::swing::{Combos, Swings}};
use common_bevy::{
    components::{ entity_type::{ actor::ActorIdentity, EntityType }, equipment::{ Equipment, Slot }, heading::{ Course, Heading }, keybits::KeyBits, position::{ Position, VisualPosition }, status::Status, * },
    message::{ AbilityType, Do, Event, Outcome },
    moment::{ lasting, Moment },
    resources::map::Map,
    systems::movement::{ fall_time, support_y_from, swimming },
};

/// An actor's clips, each found in its GLB by name: the rest pose, the
/// idle, the walk, the jog and the run, the swim and the tread afloat, then the
/// one-shots. An actor's asset holds
/// whichever it has; `Clips` says which.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Clip {
    Tee,
    Idle,
    Walk,
    /// Between the two: a settler's pace. Only the peoples' bodies have it.
    Jog,
    Run,
    Back,
    /// Afloat and moving: a cycle that declares the water it covers.
    Swim,
    /// Afloat and still.
    Tread,
    /// Stepping round on the spot, a body on four legs, to its left; played
    /// backward, to its right.
    Turn,
    /// A jump from a stand, or a fall.
    Jump,
    /// A jump taken at a run by a body on four legs: the forelegs planted,
    /// the hind collected under it.
    Hurdle,
    /// One by a body on two, off its left foot, and off its right.
    HurdleLeft,
    HurdleRight,
    Attack,
    Counter,
    Frenzy,
    Parry,
    Disengage,
    /// The heavy blow of a body, where its attack is the simple one: every one
    /// that fights has both.
    Heavy,
    /// The ground struck: only a body that bursts it has it.
    Slam,
    Chop,
    Mine,
    Pickup,
    /// Busy with its hands at whatever it is raising.
    Work,
    /// Asleep on the ground.
    Sleep,
    /// Head down at the grass, an animal at its ease.
    Grazing,
    Mounted,
    /// Hanging under a glider.
    Glide,
    /// On skis: running, pushing along, braking, and in the air.
    Ski,
    SkiPush,
    SkiPlough,
    SkiAir,
    /// Struck down: a one-shot from its stance to where it lies, held there.
    Death,
}

impl Clip {
    pub const ALL: [Clip; 33] = [
        Clip::Tee, Clip::Idle, Clip::Walk, Clip::Jog, Clip::Run, Clip::Back, Clip::Swim, Clip::Tread,
        Clip::Turn, Clip::Jump, Clip::Hurdle, Clip::HurdleLeft, Clip::HurdleRight, Clip::Attack, Clip::Counter,
        Clip::Frenzy, Clip::Parry, Clip::Disengage, Clip::Heavy, Clip::Slam,
        Clip::Chop, Clip::Mine, Clip::Pickup, Clip::Work, Clip::Sleep, Clip::Grazing, Clip::Mounted, Clip::Glide,
        Clip::Ski, Clip::SkiPush, Clip::SkiPlough, Clip::SkiAir,
        Clip::Death,
    ];

    /// The one-shots an ability plays, each held until it ends.
    const ONE_SHOTS: [Clip; 7] = [Clip::Attack, Clip::Heavy, Clip::Slam, Clip::Counter, Clip::Frenzy, Clip::Parry, Clip::Disengage];

    /// The jumps, each a whole one with moments of its own.
    const JUMPS: [Clip; 4] = [Clip::Jump, Clip::Hurdle, Clip::HurdleLeft, Clip::HurdleRight];

    /// The cycles that cover ground ahead, slowest first.
    const GAITS: [Clip; 3] = [Clip::Walk, Clip::Jog, Clip::Run];

    /// Every cycle that declares the ground it covers: the gaits ahead, the
    /// one moving back against the facing, and the swim.
    const STRIDED: [Clip; 5] = [Clip::Walk, Clip::Jog, Clip::Run, Clip::Back, Clip::Swim];

    /// The animation's name in the asset.
    pub fn name(self) -> &'static str {
        match self {
            Clip::Tee => "_tee",
            Clip::Idle => "idle",
            Clip::Walk => "walk",
            Clip::Jog => "jog",
            Clip::Run => "run",
            Clip::Back => "back",
            Clip::Swim => "swim",
            Clip::Tread => "tread",
            Clip::Turn => "turn",
            Clip::Jump => "jump",
            Clip::Hurdle => "hurdle",
            Clip::HurdleLeft => "hurdle_left",
            Clip::HurdleRight => "hurdle_right",
            Clip::Attack => "attack",
            Clip::Counter => "counter",
            Clip::Frenzy => "frenzy",
            Clip::Parry => "parry",
            Clip::Disengage => "disengage",
            Clip::Heavy => "heavy",
            Clip::Slam => "slam",
            Clip::Chop => "chop",
            Clip::Mine => "mine",
            Clip::Pickup => "pickup",
            Clip::Work => "work",
            Clip::Sleep => "sleep",
            Clip::Grazing => "graze",
            Clip::Mounted => "mounted",
            Clip::Ski => "ski",
            Clip::SkiPush => "ski_push",
            Clip::SkiPlough => "ski_plough",
            Clip::SkiAir => "ski_air",
            Clip::Glide => "glide",
            Clip::Death => "death",
        }
    }

    /// The clip what an actor does at a gather plays: its work's loop, or
    /// the stoop to its pile; none on the road, where it walks.
    pub fn of_gathering(activity: common::gathering::Activity) -> Option<Clip> {
        Some(match activity {
            common::gathering::Activity::Haul | common::gathering::Activity::Placed(_) => return None,
            common::gathering::Activity::Work(_) | common::gathering::Activity::Raise(_) | common::gathering::Activity::Raze(_) => match activity.work()? {
                common::gathering::Work::Chop => Clip::Chop,
                common::gathering::Work::Mine => Clip::Mine,
                common::gathering::Work::Build => Clip::Work,
            },
            common::gathering::Activity::Pickup => Clip::Pickup,
            common::gathering::Activity::Sleep => Clip::Sleep,
        })
    }

    /// The one-shot an ability plays: a strike and a rune cut ahead the
    /// attack, a block the parry, whatever the off hand holds, a move the
    /// disengage, whichever way it goes, and a Frenzy its own. A stance plays
    /// none: what it leaves on its user shows it.
    pub fn of(ability: AbilityType) -> Option<Clip> {
        match ability {
            AbilityType::Overpower | AbilityType::Punish | AbilityType::Backstab
            | AbilityType::Kick | AbilityType::Defy | AbilityType::Lunge => Some(Clip::Attack),
            AbilityType::Rend | AbilityType::Shiv | AbilityType::Skewer | AbilityType::Reprisal | AbilityType::Maul
            | AbilityType::Graze => Some(Clip::Attack),
            AbilityType::Drag | AbilityType::Empower | AbilityType::Distract | AbilityType::Push
            | AbilityType::SharpenedBlades | AbilityType::Ward => Some(Clip::Attack),
            AbilityType::Frenzy => Some(Clip::Frenzy),
            AbilityType::Leap => Some(Clip::Disengage),
            AbilityType::PerfectStride | AbilityType::Bloodlust | AbilityType::Brace | AbilityType::Surge | AbilityType::Vigil | AbilityType::Lurk => None,
            AbilityType::Clash | AbilityType::Counter | AbilityType::Parry => Some(Clip::Parry),
            AbilityType::Sidestep | AbilityType::Pounce => Some(Clip::Disengage),
            AbilityType::Yank => Some(Clip::Counter),
            // A player's swing is no one-shot (`systems::swing`)
            AbilityType::Cut | AbilityType::Backcut | AbilityType::Cleave => None,
            AbilityType::Bite | AbilityType::Snap | AbilityType::Slash
            | AbilityType::Slip | AbilityType::Nick | AbilityType::Fade => Some(Clip::Attack),
            AbilityType::Rush | AbilityType::Swipe | AbilityType::Smash | AbilityType::Riposte => Some(Clip::Heavy),
            AbilityType::Slam => Some(Clip::Slam),
            AbilityType::Flurry => Some(Clip::Frenzy),
        }
    }

    /// The one-shot a skill plays over the slide that carries its user
    /// clear as its blow lands, after the swing ([`Clip::of`]): the
    /// disengage, as a Leap clear plays. A Flurry's own clip springs clear.
    pub fn clear(ability: AbilityType) -> Option<Clip> {
        matches!(ability, AbilityType::Graze | AbilityType::Nick | AbilityType::Fade).then_some(Clip::Disengage)
    }

    /// What an actor whose asset lacks this one-shot plays instead: a
    /// Frenzy and a heavy blow fall back to the attack, a slam to the heavy blow.
    /// A Leap has none, drawn by its displacement alone.
    fn stand_in(self) -> Option<Clip> {
        match self {
            Clip::Frenzy | Clip::Heavy => Some(Clip::Attack),
            Clip::Slam => Some(Clip::Heavy),
            _ => None,
        }
    }
}

/// The actor's GLB, held from spawn so the root asset — which names the
/// animations — is loaded and kept by the time its scene is ready; loaded
/// by its scene label alone, nothing holds the root and it can be gone.
#[derive(Component)]
pub struct Rig(pub Handle<Gltf>);

/// What a clip declares in the asset's extras, under `animgen` on the
/// armature node, keyed by the clip's name: its length in seconds, the
/// ground one cycle covers in the model's units — zero for a clip that
/// covers none — a jump's three moments, the moment a blow meets what it
/// hits, or of a swing each of its blows, and how far a cycle turns the body
/// to its left, in degrees.
#[derive(Clone, Debug, Deserialize)]
struct Declaration {
    stride: Option<f32>,
    seconds: Option<f32>,
    flights: Option<Vec<[f32; 2]>>,
    leave: Option<f32>,
    freeze: Option<f32>,
    land: Option<f32>,
    strike: Option<f32>,
    blows: Option<Vec<Landing>>,
    turns: Option<f32>,
}

/// One blow of a clip that strikes several, in seconds into it: when it meets
/// what it hits, and where it is held before the next, none behind the last.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Landing {
    pub strike: f32,
    pub freeze: Option<f32>,
}

#[derive(Deserialize)]
struct Extras {
    animgen: HashMap<String, Declaration>,
}

/// A jump's three moments, seconds into its clip: when the body leaves its
/// stance, the pose held through the air, and when it takes the ground
/// back. The clip never rises; the physics carries the actor, and the clip
/// is played through its push as the physics has the actor crouch, on to the
/// freeze, held, then on to the end.
#[derive(Clone, Copy, Debug)]
pub struct Moments {
    pub leave: f32,
    pub freeze: f32,
    pub land: f32,
}

/// A cycle that covers ground: `length` in the model's units per cycle,
/// over `seconds` as authored, and each moment of it no foot is down,
/// seconds (start, end) — an end may run past the cycle's.
#[derive(Clone, Debug)]
pub struct Stride {
    pub length: f32,
    pub seconds: f32,
    pub flights: Vec<[f32; 2]>,
}

impl Stride {
    /// The playback rate that keeps the feet planted on ground passing at
    /// `speed` world units a second, under an actor drawn at `scale`.
    fn rate(&self, speed: f32, scale: f32) -> f32 {
        speed * self.seconds / (self.length * scale)
    }

    /// The hurdle off the foot that is down `t` seconds into a run on two
    /// legs, or is the next to land: the left lands as the cycle starts and
    /// the right half way through it, each down until a flight begins.
    fn foot(&self, t: f32) -> Clip {
        let leaves = self.flights.first().map_or(0.0, |&[start, _]| start);
        if (t - leaves).rem_euclid(self.seconds) < self.seconds / 2.0 { Clip::HurdleRight } else { Clip::HurdleLeft }
    }

    /// The speed to play the gait at, `t` seconds into its cycle, when the
    /// ground asks `rate` of it. Faster than authored, a lofted gait keeps
    /// its footfall and its cycle: a contact plays at `rate`, so the
    /// planted foot stays put, and every flight slower than authored by
    /// the time that saves, so a cycle lasts as authored while the physics
    /// carries the actor on through the air. A gait with no flight, or
    /// ground slower than its pace, plays at `rate` throughout.
    fn lope(&self, rate: f32, t: f32) -> f32 {
        if rate <= 1.0 || self.flights.is_empty() {
            return rate;
        }
        let flying = self.flights.iter().any(|&[start, end]| {
            let t = if t < start { t + self.seconds } else { t };
            t < end
        });
        if !flying {
            return rate;
        }
        let air: f32 = self.flights.iter().map(|[start, end]| end - start).sum();
        air / (self.seconds - (self.seconds - air) / rate)
    }
}

/// The slowest and the fastest a clip's wind-up plays against its authored
/// rate. An activation longer than the slowest fills starts the clip late;
/// one shorter than the fastest fills starts it part-way in.
const SLOWEST: f32 = 0.5;
const FASTEST: f32 = 2.0;

/// How a clip that strikes `strike` seconds in is played against an
/// activation, so the strike falls as the activation ends: its wind-up at
/// `rate`, the clip's time a function of the time the activation has left
/// alone, so a client that hears of it late draws the same pose.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Swing {
    strike: f32,
    rate: f32,
}

impl Swing {
    /// The swing for an activation `length` seconds long: the rate that
    /// fills it with the wind-up, held within the band.
    fn new(strike: f32, length: f32) -> Swing {
        let rate = if length > 0.0 { (strike / length).clamp(SLOWEST, FASTEST) } else { FASTEST };
        Swing { strike, rate }
    }

    /// Where the clip stands with `left` seconds of the activation to
    /// run, None while it has yet to start.
    fn at(&self, left: f32) -> Option<f32> {
        let seconds = self.strike - left * self.rate;
        (seconds >= 0.0).then_some(seconds)
    }
}

/// The slowest a turn on the spot is stepped, against its authored rate.
const SLOWEST_STEP: f32 = 0.25;

/// How much nearer its authored pace the other gait must play before an
/// actor changes to it, as a ratio, so a pace between the two holds one.
const GAIT_SWITCH: f32 = 1.25;

/// The node in an actor's animation graph for each clip its asset holds,
/// each jump's moments and each gait's stride where it declares them, on
/// the entity with its `AnimationPlayer`; a clip the asset lacks has no
/// node.
#[derive(Component, Default)]
pub struct Clips {
    nodes: HashMap<Clip, AnimationNodeIndex>,
    jumps: HashMap<Clip, Moments>,
    strides: HashMap<Clip, Stride>,
    freezes: HashMap<Clip, f32>,
    strikes: HashMap<Clip, f32>,
    /// How fast [`Clip::Turn`] turns the body as authored, in radians a
    /// second
    turns: Option<f32>,
}

impl Clips {
    /// Builds an actor's graph from the animations its GLB names, one node
    /// per clip it holds and those of its swings, and reads what its armature
    /// node declares.
    pub fn from_gltf(gltf: &Gltf, nodes: &Assets<GltfNode>) -> (AnimationGraph, Clips, Combos) {
        let mut graph = AnimationGraph::new();
        let mut clips = Clips::default();
        for clip in Clip::ALL {
            if let Some(handle) = gltf.named_animations.get(clip.name()) {
                clips.nodes.insert(clip, graph.add_clip(handle.clone(), 1.0, graph.root));
            }
        }
        let Some((declared, size)) = gltf.nodes.iter()
            .filter_map(|h| nodes.get(h))
            .find_map(|node| Some((serde_json::from_str::<Extras>(&node.extras.as_ref()?.value).ok()?, node.transform.scale.y)))
        else {
            return (graph, clips, Combos::default());
        };
        clips.declare(&declared, size);
        let combos = Combos::from_gltf(gltf, nodes, &mut graph, |name| {
            let declared = declared.animgen.get(name)?;
            Some((declared.blows.clone()?, declared.seconds?))
        });
        (graph, clips, combos)
    }

    /// Takes what the asset declares of each clip, its lengths on a body its
    /// root stands `size` times as large.
    fn declare(&mut self, declared: &Extras, size: f32) {
        let clips = self;
        for clip in Clip::JUMPS {
            let moments = declared.animgen.get(clip.name()).and_then(|d| Some(Moments { leave: d.leave?, freeze: d.freeze?, land: d.land? }));
            clips.jumps.extend(moments.map(|moments| (clip, moments)));
        }
        for clip in Clip::ALL {
            let Some(d) = declared.animgen.get(clip.name()) else { continue };
            if let Some(freeze) = d.freeze {
                clips.freezes.insert(clip, freeze);
            }
            if let Some(strike) = d.strike {
                clips.strikes.insert(clip, strike);
            }
        }
        clips.turns = declared.animgen.get(Clip::Turn.name()).and_then(|d| Some(d.turns?.to_radians() / d.seconds?)).filter(|&pace| pace > 0.0);
        for clip in Clip::STRIDED {
            let Some(d) = declared.animgen.get(clip.name()) else { continue };
            if let (Some(length), Some(seconds)) = (d.stride, d.seconds) {
                if length > 0.0 && seconds > 0.0 {
                    clips.strides.insert(clip, Stride { length: length * size, seconds, flights: d.flights.clone().unwrap_or_default() });
                }
            }
        }
    }

    /// Clips of a body whose file names `held`, for a test.
    #[cfg(test)]
    pub fn holding(held: &[Clip]) -> Clips {
        Clips { nodes: held.iter().enumerate().map(|(k, &clip)| (clip, AnimationNodeIndex::new(k + 1))).collect(), ..default() }
    }

    pub fn node(&self, clip: Clip) -> Option<AnimationNodeIndex> {
        self.nodes.get(&clip).copied()
    }

    /// The node an ability's `clip` plays at, the clip itself where the
    /// asset has it and its stand-in where not, with the clip it is.
    fn playing(&self, clip: Clip) -> Option<(Clip, AnimationNodeIndex)> {
        std::iter::successors(Some(clip), |clip| clip.stand_in()).find_map(|clip| Some((clip, self.node(clip)?)))
    }

    /// Whether `node` plays `clip`.
    pub fn is(&self, node: AnimationNodeIndex, clip: Clip) -> bool {
        self.node(clip) == Some(node)
    }

    /// The moment `clip` is held at, where it declares one.
    fn freeze(&self, clip: Clip) -> Option<f32> {
        self.freezes.get(&clip).copied()
    }

    /// The moment `clip`'s blow meets what it hits, where it declares one.
    fn strike(&self, clip: Clip) -> Option<f32> {
        self.strikes.get(&clip).copied()
    }

    /// The jump one plays, and its moments, where the asset has one and
    /// declares them: taken `at` a run, the gait it runs in and how many
    /// seconds into it, the hurdle its body has, and else, or where it has
    /// none, the jump from a stand.
    fn jump(&self, at: Option<(AnimationNodeIndex, f32)>) -> Option<(AnimationNodeIndex, Moments)> {
        let foot = at.and_then(|(gait, t)| Some(self.stride_of(gait)?.foot(t)));
        at.map(|_| Clip::Hurdle).into_iter().chain(foot).chain([Clip::Jump])
            .find_map(|clip| Some((self.node(clip)?, *self.jumps.get(&clip)?)))
    }

    /// The moments of the jump `node` plays, where it plays one.
    fn jumping(&self, node: AnimationNodeIndex) -> Option<Moments> {
        self.jumps.iter().find(|&(&clip, _)| self.is(node, clip)).map(|(_, &moments)| moments)
    }

    /// The steps of a body whose trunk comes round at `pace` on the spot, in
    /// radians a second to its left, and their rate, backward to its right,
    /// where its asset has them: none too slow to be a step.
    fn turn(&self, pace: f32) -> Option<(AnimationNodeIndex, f32)> {
        let rate = pace / self.turns?;
        Some((self.node(Clip::Turn)?, rate)).filter(|_| rate.abs() > SLOWEST_STEP)
    }

    /// Whether `node` plays a gait, ahead or back.
    fn is_gait(&self, node: AnimationNodeIndex) -> bool {
        Clip::STRIDED.iter().any(|&clip| self.is(node, clip))
    }

    /// The stride of the gait `node` plays, where the asset declares one.
    fn stride_of(&self, node: AnimationNodeIndex) -> Option<&Stride> {
        Clip::STRIDED.iter().find(|&&clip| self.is(node, clip)).and_then(|clip| self.strides.get(clip))
    }

    /// The gait an actor moving back against its facing at `speed` plays
    /// under `scale`, and its rate, where its asset has one that declares
    /// its stride; played forward, as authored.
    fn back(&self, speed: f32, scale: f32) -> Option<(AnimationNodeIndex, f32)> {
        Some((self.node(Clip::Back)?, self.strides.get(&Clip::Back)?.rate(speed, scale)))
    }

    /// The swim of an actor afloat covering water at `speed` under
    /// `scale`, and its rate, where its asset has one: at the rate its
    /// declared stride asks, else as authored. Moving back, it plays in
    /// reverse.
    fn swim(&self, speed: f32, scale: f32) -> Option<(AnimationNodeIndex, f32)> {
        Some((self.node(Clip::Swim)?, self.strides.get(&Clip::Swim).map_or(1.0, |stride| stride.rate(speed, scale))))
    }

    /// The gait an actor covering ground at `speed` plays under `scale`,
    /// and its rate: of the gaits with a declared stride, the one whose
    /// rate lies nearest its authored pace, `current` held until another
    /// is nearer by [`GAIT_SWITCH`]. With none declared, the walk as
    /// authored.
    fn gait(&self, speed: f32, scale: f32, current: Option<AnimationNodeIndex>) -> Option<(AnimationNodeIndex, f32)> {
        // How far a rate lies from the authored pace, the current gait's
        // taken as nearer by the switch margin.
        let cost = |node, rate: f32| rate.ln().abs() - if Some(node) == current { GAIT_SWITCH.ln() } else { 0.0 };
        Clip::GAITS.iter()
            .filter_map(|clip| Some((self.node(*clip)?, self.strides.get(clip)?.rate(speed, scale))))
            .min_by(|a, b| cost(a.0, a.1).total_cmp(&cost(b.0, b.1)))
            .or_else(|| Some((self.node(Clip::Walk)?, 1.0)))
    }
}

/// Where an actor's jump clip is, on the actor jumping or in the air:
/// crouching up to the leave; rising to the freeze; held there while the
/// physics carries it; reaching for the ground as the arc ends; caught at
/// the landing pose until the ground arrives; landed, playing out to the end
/// where the actor stands.
#[derive(Component)]
pub struct Jumping(Phase);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Crouching,
    Rising,
    Held,
    Reaching,
    Caught,
    Landed,
}

impl Jumping {
    /// Starts the clip for one in `air`: crouched, so the leave comes as the
    /// crouch ends, as a blow comes as its activation does; from the leave
    /// for one that rises; straight to the held pose for a fall.
    fn start(anim: &mut ActiveAnimation, moments: Moments, air: Air) -> Jumping {
        match air {
            Air::Crouching { left, .. } => {
                let left = left as f32 / 1000.0;
                let swing = Swing::new(moments.leave, left);
                anim.set_seek_time(swing.at(left).unwrap_or(0.0)).set_speed(swing.rate);
                Jumping(Phase::Crouching)
            }
            Air::Rising(_) => {
                anim.set_seek_time(moments.leave).set_speed(1.0);
                Jumping(Phase::Rising)
            }
            _ => {
                Self::hold(anim, moments.freeze);
                Jumping(Phase::Held)
            }
        }
    }

    /// Holds the clip at `seconds`. By speed, not `pause`: a transition
    /// away from the clip — an ability played over it — fades a playing
    /// animation out and leaves a paused one in at full weight.
    fn hold(anim: &mut ActiveAnimation, seconds: f32) {
        anim.set_seek_time(seconds).set_speed(0.0);
    }

    /// Moves the clip on for this frame: `air` what the physics has the
    /// actor doing, `to_land` how long its fall has left, if falling,
    /// `travels` whether it covers ground. Returns whether the jump is over:
    /// one that lands and travels on is in its gait at once, since the
    /// clip's landing keeps its feet where they came down.
    fn advance(&mut self, anim: &mut ActiveAnimation, moments: Moments, air: Air, to_land: Option<f32>, travels: bool) -> bool {
        if air.grounded() && self.0 != Phase::Landed {
            // The ground came: whatever was left before the landing pose
            // is skipped, and the clip plays out from there.
            anim.set_seek_time(anim.seek_time().max(moments.land)).set_speed(1.0);
            self.0 = Phase::Landed;
            return travels;
        }
        match self.0 {
            Phase::Crouching if !air.held_up() => {
                anim.set_seek_time(moments.leave).set_speed(1.0);
                self.0 = Phase::Rising;
            }
            Phase::Crouching if anim.seek_time() >= moments.leave => Self::hold(anim, moments.leave),
            Phase::Rising if anim.seek_time() >= moments.freeze => {
                Self::hold(anim, moments.freeze);
                self.0 = Phase::Held;
            }
            Phase::Held if to_land.is_some_and(|t| t <= moments.land - moments.freeze) => {
                anim.set_speed(1.0);
                self.0 = Phase::Reaching;
            }
            Phase::Reaching if anim.seek_time() >= moments.land => {
                Self::hold(anim, moments.land);
                self.0 = Phase::Caught;
            }
            Phase::Landed => return travels || anim.is_finished(),
            _ => {}
        }
        false
    }
}

/// How long a jump blends in: over before its push, or it is launched half
/// in the gait it came from.
const LAUNCH: Duration = Duration::from_millis(40);
/// How long a one-shot blends in and the gaits and idle blend between.
const BLEND: Duration = Duration::from_millis(120);
/// How long a blow that springs its user clear waits to see the slide
/// begin: the two are told together and taken by different systems.
const SPRING_WAIT: Duration = Duration::from_millis(250);
const SETTLE: Duration = Duration::from_millis(300);

/// A skill's swing under way: the clip winding up to the moment its
/// activation ends.
struct WindUp {
    ability: AbilityType,
    ends: Moment,
    node: AnimationNodeIndex,
    swing: Swing,
    /// Whether the clip has begun: an activation longer than its wind-up
    /// fills at the slowest rate starts it late.
    started: bool,
}

impl WindUp {
    /// Draws the clip where it stands with `left` seconds of the
    /// activation to run. Returns whether the wind-up is over: the blow
    /// landed and the follow-through playing as authored, or the body
    /// taken by something else.
    fn advance(&mut self, left: f32, player: &mut AnimationPlayer, transitions: &mut AnimationTransitions) -> bool {
        if self.started && transitions.get_main_animation() != Some(self.node) {
            return true;
        }
        let Some(seconds) = self.swing.at(left) else { return false };
        if !self.started {
            transitions.play(player, self.node, BLEND);
            self.started = true;
        }
        let Some(anim) = player.animation_mut(self.node) else { return true };
        let landed = left <= 0.0;
        anim.set_seek_time(seconds).set_speed(if landed { 1.0 } else { self.swing.rate });
        landed
    }
}

/// Every wind-up under way, by the actor swinging.
#[derive(Default)]
pub struct WindUps(HashMap<Entity, WindUp>);

/// Plays an ability's one-shot against its activation, where the actor's
/// graph has that clip or its stand-in. A clip that declares its strike winds
/// up so the strike falls as the activation ends (`Swing`), and blends
/// back to the idle at once where the activation is interrupted or
/// cancelled. A clip declaring none plays from its start as authored, and a
/// parry's from its strike, up from its press. An activation told again
/// starts nothing (`Heard`). A blow that springs its user clear
/// ([`Clip::clear`]) plays that clip as the slide begins, and none where
/// the ground gave it no slide. A blow of a player's swing is that of what it
/// has in hand ([`Swings`]), laid over whatever its body is at. The dead swing
/// nothing.
#[allow(clippy::too_many_arguments)]
pub fn play_abilities(
    mut reader: MessageReader<Do>,
    actors: Query<(&Animates, Has<Displacing>, Option<&Equipment>), Without<DeathMarker>>,
    mut q_anim: Query<(&mut AnimationPlayer, &mut AnimationTransitions, &Clips, &Combos)>,
    mut swings: Local<HashMap<Entity, Swings>>,
    tuning: Res<common_bevy::tuning::Tuning>,
    mut heard: Local<crate::systems::combat::Heard>,
    mut winding: Local<WindUps>,
    mut springing: Local<HashMap<Entity, (Clip, Moment)>>,
    server: Res<crate::resources::Server>,
    time: Res<Time>,
) {
    let seen = Moment::ZERO + time.elapsed();
    let now = server.now(time.elapsed().as_millis());
    let chain = lasting(tuning.chain_secs);
    for message in reader.read() {
        let (ent, activation) = match message.event {
            Event::Activate { ent, activation } if heard.fresh(ent, &activation) => (ent, activation),
            Event::Resolved { ent, ability, outcome: Outcome::Interrupted | Outcome::Cancelled, .. } => {
                if let Some(swung) = swings.get_mut(&ent).filter(|_| AbilityType::SWING.contains(&ability)) {
                    swung.let_go(now);
                }
                if winding.0.get(&ent).is_some_and(|wound| wound.ability == ability) {
                    let wound = winding.0.remove(&ent).expect("found above");
                    let Ok((animates, ..)) = actors.get(ent) else { continue };
                    let Ok((mut player, mut transitions, clips, _)) = q_anim.get_mut(animates.0) else { continue };
                    if let Some(idle) = clips.node(Clip::Idle).filter(|_| wound.started && transitions.get_main_animation() == Some(wound.node)) {
                        transitions.play(&mut player, idle, BLEND).set_speed(1.).repeat();
                    }
                }
                continue;
            }
            Event::Resolved { ent, ability, outcome: Outcome::Landed | Outcome::Blocked | Outcome::Missed, dot: false, .. } => {
                if let Some(clip) = Clip::clear(ability) {
                    springing.insert(ent, (clip, seen + SPRING_WAIT));
                }
                continue;
            }
            _ => continue,
        };
        let ability = activation.ability;
        let Ok((animates, _, worn)) = actors.get(ent) else { continue };
        let Ok((mut player, mut transitions, clips, combos)) = q_anim.get_mut(animates.0) else { continue };
        let held = worn.and_then(|worn| worn.worn(Slot::MainHand)).map(|item| item.piece.set().kind);
        let swung = swings.entry(ent).or_insert_with(|| Swings::on(animates.0));
        if swung.begin(combos, &activation, held, chain) {
            // What it was at besides is over, and its legs are its own again
            winding.0.remove(&ent);
            let busy = transitions.get_main_animation().is_some_and(|node| Clip::ONE_SHOTS.iter().any(|&clip| clips.is(node, clip)));
            if let Some(idle) = clips.node(Clip::Idle).filter(|_| busy) {
                transitions.play(&mut player, idle, BLEND).set_speed(1.).repeat();
            }
            continue;
        }
        let Some(clip) = Clip::of(ability) else { continue };
        swung.let_go(now);
        let Some((clip, node)) = clips.playing(clip) else { continue };
        match clips.strike(clip) {
            // A parry is up from its press, so its sweep is shown then
            strike if ability == AbilityType::Parry => {
                let anim = transitions.play(&mut player, node, BLEND).set_speed(1.0);
                if let Some(strike) = strike {
                    anim.set_seek_time(strike);
                }
            }
            Some(strike) => {
                let swing = Swing::new(strike, activation.length.as_secs_f32());
                winding.0.insert(ent, WindUp { ability, ends: activation.ends(), node, swing, started: false });
            }
            None => {
                transitions.play(&mut player, node, BLEND).set_speed(1.0);
            }
        }
    }

    swings.retain(|&ent, swung| {
        let Ok((mut player, transitions, clips, combos)) = q_anim.get_mut(swung.player) else { return false };
        if actors.get(ent).is_err() {
            swung.stop(combos, &mut player);
            return false;
        }
        let stands = transitions.get_main_animation().is_some_and(|node| clips.is(node, Clip::Idle));
        swung.lay(combos, &mut player, now, chain, stands, time.delta())
    });
    winding.0.retain(|&ent, wound| {
        let Ok((animates, ..)) = actors.get(ent) else { return false };
        let Ok((mut player, mut transitions, ..)) = q_anim.get_mut(animates.0) else { return false };
        !wound.advance(now.until(wound.ends).as_secs_f32(), &mut player, &mut transitions)
    });
    springing.retain(|&ent, &mut (clip, until)| {
        let Ok((animates, sliding, _)) = actors.get(ent) else { return false };
        if !sliding {
            return seen < until;
        }
        if let Ok((mut player, mut transitions, clips, _)) = q_anim.get_mut(animates.0) {
            if let Some(node) = clips.node(clip) {
                transitions.play(&mut player, node, BLEND).set_speed(1.0);
            }
        }
        false
    });
}

/// How long an actor's fall, `fallen_ms` old, has left, in seconds: it
/// falls onto the standing level of the tile under it.
fn time_to_land(at: Vec3, fallen_ms: f32, draft: f32, map: &Map, origin: &crate::resources::RenderOrigin) -> Option<f32> {
    let here = origin.tile_at(map, at);
    let floor = map.stood(here)?;
    Some(fall_time(at.y - support_y_from(origin.tile(), at.xz(), floor, draft, map), fallen_ms) / 1000.0)
}

/// How long an animal at its ease keeps its head down, or up, before the
/// other.
const SPELL: Duration = Duration::from_secs(9);

/// Whether `ent`, standing at its ease, has its head down at `now`: one
/// spell of [`SPELL`] in two, each animal's turning over at a moment of its
/// own.
fn grazes(ent: Entity, now: Duration) -> bool {
    let offset = ent.index_u32() as u128 * 2_654_435_761 % (2 * SPELL.as_millis());
    (now.as_millis() + offset) / SPELL.as_millis() % 2 == 0
}

/// Under how fast, in world units a second, a skier's push is seen to begin, and
/// how fast it goes before that ends: over what it comes to by pushing
/// (`Setting::SkiPush`), or the two would change places at that speed. Faster, a
/// push does nothing.
const PUSHED: [f32; 2] = [6.6, 7.8];

/// What a skier is at, going at `speed` with its keys as `course` has them, and
/// whether it `pushes` already.
fn skiing(aloft: bool, course: Option<Course>, speed: f32, pushes: bool) -> Clip {
    match course {
        _ if aloft => Clip::SkiAir,
        Some(course) if course.aback() => Clip::SkiPlough,
        Some(_) if speed < PUSHED[pushes as usize] => Clip::SkiPush,
        _ => Clip::Ski,
    }
}

pub fn update(
    mut commands: Commands,
    mut query: Query<(Entity, &AirTime, &Animates, &VisualPosition, &Heading, &Transform, Option<&mut Jumping>, Option<&crate::systems::gathering::Gathering>, Option<&crate::systems::mount::Mount>, Option<&EntityType>, Option<&Status>, (Has<behind::Behind>, Option<&RemoteMotion>, Has<DeathMarker>, Option<&KeyBits>))>,
    mut q_anim: Query<(&mut AnimationPlayer, &mut AnimationTransitions, &Clips)>,
    trunks: Query<&crate::systems::trunk::Trunk>,
    map: Res<Map>,
    origin: Res<crate::resources::RenderOrigin>,
    time: Res<Time>,
) {
    for (entity, &airtime, &animates, vis_pos, &heading, transform, jumping, gathering, mount, typ, status, (long, motion, fallen, keys)) in &mut query {
        // Entity is moving if VisualPosition is actively interpolating
        let travel = vis_pos.to - vis_pos.from;
        let is_moving = !vis_pos.is_complete() && travel.length_squared() > 0.001;
        let travels = is_moving && travel.xz().length_squared() > 0.001;
        // Every re-target starts from where the visual is, so in steady
        // motion it crosses each segment at the actor's own speed. The face
        // one longer than a tile clings to is ground it covers too.
        let covers = if long { travel.length() } else { travel.xz().length() };
        let ground_speed = if vis_pos.duration > 0.0 { covers / vis_pos.duration } else { 0.0 };
        // Moving against the facing plays the gait in reverse.
        // To a side it goes ahead, its body turned that way (`actor::update`).
        let backs = match motion.and_then(|motion| motion.course) {
            Some(course) if long => course.aback(),
            _ => travel.xz().dot(heading.to_world_dir()) < -0.2 * travel.xz().length(),
        };
        let direction = if backs { -1. } else { 1. };
        // Afloat where it is drawn, on its own body or its horse's. The
        // drawn point is taken in the render origin's frame, exact
        // however far out.
        let draft = ActorIdentity::draft_of(typ, status);
        let afloat = swimming(Position::new(origin.tile(), vis_pos.current()), draft, &map);

        // A rider's horse carries the gaits and the jump.
        let driven = mount.and_then(|m| m.driven()).unwrap_or(animates.0);
        let Ok((mut player, mut transitions, clips)) = q_anim.get_mut(driven) else { continue };
        let Some(idle) = clips.node(Clip::Idle) else { continue };
        let main = transitions.get_main_animation();

        // Struck down, it does nothing else: its death plays to where it lies,
        // and the end of that holds. Stood again, it is up at once.
        let death = clips.node(Clip::Death);
        if fallen {
            if let Some(node) = death.filter(|_| main != death) {
                transitions.play(&mut player, node, BLEND).set_speed(1.0);
                commands.entity(entity).remove::<Jumping>();
            }
            continue;
        }
        if death.is_some() && main == death {
            transitions.play(&mut player, idle, Duration::ZERO).set_speed(1.).repeat();
            continue;
        }

        // The jump: started as the actor crouches for it, held at its
        // freeze while the physics carries the actor, let reach for the
        // ground as the fall ends, and played out once the ground comes.
        // Anything else playing over it — an ability — ends it.
        let airborne = airtime.step.airborne();
        let blend = if matches!(airtime.step, Air::Crouching { .. } | Air::Rising(_)) { LAUNCH } else { BLEND };
        // Under a glider it hangs from the bar for as long as it glides,
        // where its asset has the clip; one without holds its jump's air.
        if let Some(node) = clips.node(Clip::Glide).filter(|_| airtime.step == Air::Gliding) {
            if jumping.is_some() {
                commands.entity(entity).remove::<Jumping>();
            }
            if main != Some(node) {
                transitions.play(&mut player, node, BLEND).set_speed(1.).repeat();
            }
            continue;
        }
        // On skis its feet stay where they are on them, and its body does the rest.
        let course = keys.and_then(KeyBits::course).or(motion.and_then(|motion| motion.course));
        let skis = status.and_then(|status| status.mounted) == Some(common::mount::Kind::Skis);
        if let Some(node) = clips.node(skiing(!airtime.step.held_up(), course, ground_speed, main.is_some_and(|node| clips.is(node, Clip::SkiPush)))).filter(|_| skis) {
            if jumping.is_some() {
                commands.entity(entity).remove::<Jumping>();
            }
            if main != Some(node) {
                transitions.play(&mut player, node, SETTLE).set_speed(1.).repeat();
            }
            continue;
        }
        let stood = clips.jump(None);
        let playing = main.and_then(|node| Some((node, clips.jumping(node)?)));
        match (playing, jumping) {
            (Some((node, moments)), Some(mut jumping)) => {
                if let Some((node, moments)) = stood.filter(|_| airborne && jumping.0 == Phase::Landed) {
                    let anim = transitions.play(&mut player, node, blend);
                    *jumping = Jumping::start(anim, moments, airtime.step);
                    continue;
                }
                let to_land = match airtime.step {
                    Air::Falling(age) => time_to_land(vis_pos.current(), age as f32, draft, &map, &origin),
                    _ => None,
                };
                let Some(anim) = player.animation_mut(node) else { continue };
                if jumping.advance(anim, moments, airtime.step, to_land, travels) {
                    commands.entity(entity).remove::<Jumping>();
                } else {
                    continue;
                }
            }
            (_, None) if airborne && stood.is_some() => {
                // At a jog or a run ahead, wound up or already off, it is
                // the jump of one that runs.
                let running = main.filter(|&node| [Clip::Jog, Clip::Run].iter().any(|&gait| clips.is(node, gait)) && blend == LAUNCH && direction > 0.0);
                let at = running.and_then(|node| Some((node, player.animation(node)?.seek_time())));
                let Some((node, moments)) = clips.jump(at) else { continue };
                let anim = transitions.play(&mut player, node, blend);
                commands.entity(entity).insert(Jumping::start(anim, moments, airtime.step));
                continue;
            }
            (_, Some(_)) => {
                commands.entity(entity).remove::<Jumping>();
            }
            _ => {}
        }

        // An ability's one-shot holds the actor until it ends.
        if let Some(node) = main {
            let one_shot = Clip::ONE_SHOTS.iter().any(|&clip| clips.is(node, clip));
            if one_shot && player.animation(node).is_some_and(|a| !a.is_finished()) {
                continue;
            }
        }
        // At work, the actor loops its work's clip; stooped to its pile and
        // standing, it plays the pickup to its freeze and holds there by
        // speed. Either where its asset has the clip.
        let clip = gathering.and_then(|g| Clip::of_gathering(g.0));
        if let Some(node) = clip.filter(|&c| c != Clip::Pickup || !is_moving).and_then(|c| clips.node(c)) {
            if main != Some(node) {
                let anim = transitions.play(&mut player, node, SETTLE).set_speed(1.);
                if clip != Some(Clip::Pickup) {
                    anim.repeat();
                }
            } else if let (Some(freeze), Some(anim)) = (clip.and_then(|c| clips.freeze(c)), player.animation_mut(node)) {
                if anim.seek_time() >= freeze {
                    anim.set_seek_time(freeze).set_speed(0.0);
                }
            }
            continue;
        }
        // An actor with no jump keeps its gait in the air.
        if is_moving || (airborne && stood.is_none()) {
            let current = main.filter(|&node| clips.is_gait(node));
            // Afloat it swims, where its asset has a swim; moving back, an
            // actor with a gait for it plays that forward, and one without
            // plays its gait ahead, or its swim, in reverse.
            let swim = if afloat { clips.swim(ground_speed, transform.scale.y) } else { None };
            let back = if direction < 0.0 && swim.is_none() { clips.back(ground_speed, transform.scale.y) } else { None };
            let (gait, rate, direction) = match swim.or(back).or_else(|| clips.gait(ground_speed, transform.scale.y, current)) {
                Some((node, rate)) if back.is_some() => (node, rate, 1.0),
                Some((node, rate)) => (node, rate, direction),
                None => continue,
            };
            if main != Some(gait) {
                // The gaits all land the same foot at the start of their
                // cycle, so a change carries the cycle's phase across.
                let phase = current
                    .and_then(|node| Some(player.animation(node)?.seek_time() / clips.stride_of(node)?.seconds))
                    .map(|phase| phase.rem_euclid(1.0));
                let anim = transitions.play(&mut player, gait, SETTLE).set_speed(rate * direction).repeat();
                if let (Some(phase), Some(stride)) = (phase, clips.stride_of(gait)) {
                    anim.set_seek_time(phase * stride.seconds);
                }
            } else if let Some(anim) = player.animation_mut(gait) {
                // Forward, a lofted gait keeps its footfall and slows its
                // flights to cover the rest (`Stride::lope`).
                let speed = match clips.stride_of(gait) {
                    Some(stride) if direction > 0.0 => stride.lope(rate, anim.seek_time().rem_euclid(stride.seconds)),
                    _ => rate * direction,
                };
                anim.set_speed(speed);
            }
        } else if let Some((node, rate)) = trunks.get(mount.map_or(entity, |mount| mount.horse())).ok()
            .filter(|_| !afloat).and_then(|trunk| clips.turn(trunk.pace()))
        {
            // Its trunk comes round after its head, on its own feet.
            if main != Some(node) {
                transitions.play(&mut player, node, SETTLE).set_speed(rate).repeat();
            } else if let Some(anim) = player.animation_mut(node) {
                anim.set_speed(rate);
            }
        } else {
            // Afloat and still it treads the water, where its asset can.
            // At its ease, held to a walk with nothing to fight, one whose
            // asset grazes does, by spells.
            let grazing = clips.node(Clip::Grazing).filter(|_| status.is_some_and(|status| status.burden) && grazes(entity, time.elapsed()));
            let rest = clips.node(Clip::Tread).filter(|_| afloat).or(grazing).unwrap_or(idle);
            if main != Some(rest) {
                transitions.play(&mut player, rest, SETTLE).set_speed(1.).repeat();
            }
        }
    }
}

/// What the file of a body says is in it.
#[cfg(test)]
pub fn file_of(body: &str) -> serde_json::Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../assets/actors/{body}-basic.glb"));
    let file = std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    // Behind the file's header, the length of its JSON, a word saying it
    // is that, and the JSON
    let length = u32::from_le_bytes(file[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&file[20..20 + length]).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lofted() -> Stride {
        Stride { length: 2.0, seconds: 1.0, flights: vec![[0.1, 0.45], [0.6, 0.95]] }
    }

    /// One cycle of `stride` played as the ground asks `rate` of it, in
    /// steps of `dt`: the real seconds it took, and the least speed it
    /// played at with a foot down.
    fn cycle(stride: &Stride, rate: f32, dt: f32) -> (f32, f32) {
        let (mut t, mut real, mut grounded) = (0.0f32, 0.0f32, f32::INFINITY);
        while t < stride.seconds {
            let speed = stride.lope(rate, t);
            if !stride.flights.iter().any(|&[a, b]| a <= t && t < b) {
                grounded = grounded.min(speed);
            }
            t += speed * dt;
            real += dt;
        }
        (real, grounded)
    }

    /// How long before the activation's end the clip starts, and where in
    /// it, stepping the time left down from `length`.
    fn start(swing: &Swing, length: f32) -> (f32, f32) {
        let mut left = length;
        loop {
            if let Some(seconds) = swing.at(left) {
                return (left, seconds);
            }
            left -= 0.001;
        }
    }

    /// One that comes down running is in its gait at once, and so is one
    /// that sets off while it still picks itself up; one that stands plays
    /// its landing out.
    #[test]
    fn a_landing_is_played_out_only_where_the_actor_stands() {
        let moments = Moments { leave: 0.3, freeze: 0.4, land: 0.6 };
        let landed = |travels: bool| {
            let mut anim = ActiveAnimation::default();
            let mut jumping = Jumping::start(&mut anim, moments, Air::Rising(100));
            assert!(!jumping.advance(&mut anim, moments, Air::Falling(100), Some(0.1), travels), "in the air it is a jump, whatever it covers");
            let over = jumping.advance(&mut anim, moments, Air::Grounded, None, travels);
            assert_eq!((anim.seek_time(), anim.speed()), (moments.land, 1.0), "from its landing pose");
            (over, jumping, anim)
        };
        assert!(landed(true).0);
        let (over, mut jumping, mut anim) = landed(false);
        assert!(!over && !jumping.advance(&mut anim, moments, Air::Grounded, None, false));
        assert!(jumping.advance(&mut anim, moments, Air::Grounded, None, true));
    }

    /// Its push is played on the ground, whatever the crouch's length and
    /// however late a client hears of it, and the leave falls as the body
    /// leaves; it waits there for a body that is late to.
    #[test]
    fn a_jump_is_pushed_off_as_its_crouch_ends() {
        let moments = Moments { leave: 0.3, freeze: 0.4, land: 0.6 };
        for left in [20, 60, 100, 300, 500] {
            let mut anim = ActiveAnimation::default();
            let mut jumping = Jumping::start(&mut anim, moments, Air::Crouching { left, pace: 40, rises: 250 });
            let leaves = anim.seek_time() + anim.speed() * left as f32 / 1000.0;
            assert!(anim.seek_time() < moments.leave && (leaves - moments.leave).abs() < 1e-3, "{left} ms out it starts at {} and leaves at {leaves}", anim.seek_time());
            anim.set_seek_time(moments.leave + 0.01);
            assert!(!jumping.advance(&mut anim, moments, Air::Crouching { left: 5, pace: 40, rises: 250 }, None, true));
            assert_eq!((anim.seek_time(), anim.speed()), (moments.leave, 0.0), "it waits for the ground to go");
            assert!(!jumping.advance(&mut anim, moments, Air::Rising(250), None, true));
            assert_eq!((anim.seek_time(), anim.speed()), (moments.leave, 1.0), "and goes on as it does");
        }
    }

    /// A run jumps off the foot that is down, or lands next; a body on four
    /// legs has one hurdle; one with none jumps as from a stand, and so does
    /// whatever does not run.
    #[test]
    fn a_run_jumps_off_the_foot_it_lands_on_next() {
        let moments = |leave: f32| Moments { leave, freeze: leave + 0.1, land: leave + 0.3 };
        let has = |jumps: &[Clip]| {
            let mut clips = Clips::default();
            for (k, &clip) in [Clip::Run].iter().chain(jumps).enumerate() {
                clips.nodes.insert(clip, AnimationNodeIndex::new(k));
            }
            clips.strides.insert(Clip::Run, lofted());
            clips.jumps.extend(jumps.iter().map(|&clip| (clip, moments(0.3))));
            clips
        };
        let plays = |clips: &Clips, at: Option<f32>| {
            let run = clips.node(Clip::Run).unwrap();
            let (node, _) = clips.jump(at.map(|t| (run, t))).expect("it has a jump");
            assert!(clips.jumping(node).is_some() && clips.jumping(run).is_none());
            Clip::JUMPS.into_iter().find(|&clip| clips.is(node, clip)).unwrap()
        };
        let person = has(&[Clip::Jump, Clip::HurdleLeft, Clip::HurdleRight]);
        for (t, foot) in [(0.05, Clip::HurdleLeft), (0.3, Clip::HurdleRight), (0.55, Clip::HurdleRight), (0.8, Clip::HurdleLeft), (3.8, Clip::HurdleLeft)] {
            assert_eq!(plays(&person, Some(t)), foot, "{t} s into its run");
        }
        assert_eq!(plays(&person, None), Clip::Jump);
        assert_eq!(plays(&has(&[Clip::Jump, Clip::Hurdle]), Some(0.3)), Clip::Hurdle);
        assert_eq!(plays(&has(&[Clip::Jump]), Some(0.3)), Clip::Jump);
        assert!(has(&[]).jump(None).is_none());
    }

    #[test]
    fn inside_the_band_the_wind_up_fills_the_activation_and_strikes_at_its_end() {
        let strike = 0.6;
        for length in [0.3, 0.45, 0.6, 0.9, 1.2] {
            let swing = Swing::new(strike, length);
            let (left, seconds) = start(&swing, length);
            assert!(length - left < 0.01 && seconds < 0.01, "a {length}s activation starts its clip {left}s out, {seconds}s in");
            assert_eq!(swing.at(0.0), Some(strike), "a {length}s activation ends off its strike");
            let mut last = -1.0;
            for step in (0..10).rev() {
                let seconds = swing.at(length * step as f32 / 10.0).expect("under way");
                assert!(seconds >= last, "the clip ran back");
                last = seconds;
            }
        }
        assert!(Swing::new(strike, 0.4).rate > Swing::new(strike, 0.8).rate, "a shorter activation winds up no faster than a longer");
    }

    #[test]
    fn a_long_activation_starts_its_clip_late_and_never_crawls() {
        let strike = 0.6;
        let slowest = Swing::new(strike, strike / SLOWEST);
        for length in [1.5, 3.0, 10.0] {
            let swing = Swing::new(strike, length);
            assert_eq!(swing.rate, slowest.rate, "a {length}s activation crawls");
            assert_eq!(swing.at(length), None, "a {length}s activation starts at once");
            let (left, seconds) = start(&swing, length);
            assert!(seconds < 0.01 && (left - start(&slowest, strike / SLOWEST).0).abs() < 0.01, "it starts {left}s out, {seconds}s in");
            assert_eq!(swing.at(0.0), Some(strike));
        }
    }

    #[test]
    fn a_short_activation_starts_its_clip_part_way_in_and_never_blurs() {
        let strike = 0.6;
        let mut last = 0.0;
        for length in [0.25, 0.1, 0.0] {
            let swing = Swing::new(strike, length);
            assert_eq!(swing.rate, Swing::new(strike, strike / FASTEST).rate, "a {length}s activation blurs");
            let seconds = swing.at(length).expect("it starts at once");
            assert!(seconds > last && seconds <= strike, "a {length}s activation starts {seconds}s in");
            last = seconds;
            assert_eq!(swing.at(0.0), Some(strike));
        }
        assert_eq!(last, strike, "an activation with no length shows the strike");
    }

    #[test]
    fn every_blow_and_every_rune_swings_and_a_stance_plays_nothing() {
        use common_bevy::message::SkillKind;
        for ability in AbilityType::ALL {
            let clip = Clip::of(ability);
            match ability.kind() {
                SkillKind::Strike | SkillKind::Wound | SkillKind::Rune => {
                    let swung = clip.is_some_and(|clip| clip == Clip::Attack || clip.stand_in() == Some(Clip::Attack));
                    assert!(swung, "{ability:?} plays the attack, or a clip that falls back to it");
                }
                SkillKind::Stance => assert_eq!(clip, None, "{ability:?}"),
                SkillKind::Blow if AbilityType::SWING.contains(&ability) => assert_eq!(clip, None, "{ability:?} is a swing's"),
                SkillKind::Blow => assert!(clip.is_some_and(|clip| Clip::ONE_SHOTS.contains(&clip)), "{ability:?}"),
                SkillKind::Defence => assert!(clip.is_some_and(|clip| Clip::ONE_SHOTS.contains(&clip)), "{ability:?}"),
            }
        }
    }

    /// What the file of a body names its animations.
    fn names_in(body: &str) -> Vec<String> {
        file_of(body)["animations"].as_array().unwrap().iter().map(|clip| clip["name"].as_str().unwrap().to_owned()).collect()
    }

    /// A clip that goes by another name in the asset is played by none, and
    /// its stand-in hides that: every blow of a cycle has its own.
    #[test]
    fn every_creature_has_the_clip_of_every_blow_it_strikes() {
        use common_bevy::{animal::Animal, archetype::EnemyArchetype};
        let creatures = EnemyArchetype::ALL.map(ActorIdentity::Npc).into_iter().chain(Animal::ALL.map(ActorIdentity::Animal));
        for creature in creatures {
            let names = names_in(creature.body().unwrap());
            for clip in [Clip::Attack, Clip::Heavy] {
                assert!(names.iter().any(|name| name == clip.name()), "{creature:?} has no {}: {names:?}", clip.name());
            }
            // Only the dogs worry at a foe with bite after bite
            for &blow in creature.cycle().iter().filter(|&&blow| blow != AbilityType::Flurry) {
                let clip = Clip::of(blow).unwrap();
                assert!(names.iter().any(|name| name == clip.name()), "{creature:?} plays no {} for its {blow:?}: {names:?}", clip.name());
            }
        }
    }

    /// A skier pushing as fast as a push takes it goes on pushing, however its
    /// speed wavers there.
    #[test]
    fn a_push_is_seen_through_at_the_speed_it_comes_to() {
        let comes_to = common_bevy::settings::Settings::default().share(common::settings::Setting::SkiPush) * common_bevy::systems::movement::MOVEMENT_SPEED * 1000.0;
        for speed in [0.0, comes_to * 0.95, comes_to * 1.05] {
            for pushes in [false, true] {
                assert_eq!(skiing(false, Some(Course::AHEAD), speed, pushes), Clip::SkiPush);
            }
        }
        assert_eq!(skiing(false, Some(Course::AHEAD), 14.0, true), Clip::Ski);
        assert_eq!(skiing(false, Some(Course::BACK), 14.0, false), Clip::SkiPlough);
        assert_eq!(skiing(true, None, 14.0, false), Clip::SkiAir);
    }

    /// A block has no stand-in, so a people whose file lacks the clip stands
    /// still behind one; and one that declares no strike is shown from its
    /// start, and is up only as the parry ends.
    #[test]
    fn every_people_blocks_from_the_press() {
        for people in common::look::PEOPLES {
            let (names, file) = (names_in(people.body), file_of(people.body));
            assert!(names.iter().any(|name| name == Clip::Parry.name()), "{}: {names:?}", people.body);
            let strike = file["nodes"].as_array().unwrap().iter().find_map(|node| node.pointer("/extras/animgen/parry/strike"));
            assert!(strike.is_some_and(|strike| strike.is_number()), "{}: {strike:?}", people.body);
        }
    }

    #[test]
    fn a_one_shot_is_what_some_skill_plays() {
        for clip in Clip::ONE_SHOTS {
            let played = AbilityType::ALL.into_iter().any(|ability| Clip::of(ability) == Some(clip) || Clip::clear(ability) == Some(clip));
            assert!(played, "{clip:?}");
        }
    }

    #[test]
    fn whatever_springs_its_user_clear_swings_first() {
        let springs: Vec<AbilityType> = AbilityType::ALL.into_iter().filter(|&ability| Clip::clear(ability).is_some()).collect();
        assert!(springs.contains(&AbilityType::Graze) && springs.contains(&AbilityType::Nick), "{springs:?}");
        assert!(springs.iter().all(|&ability| Clip::of(ability) == Some(Clip::Attack)), "{springs:?}");
    }

    #[test]
    fn a_clip_declares_its_strike_or_plays_as_authored() {
        let declared: Extras = serde_json::from_str(
            r#"{"animgen":{"attack":{"stride":0.0,"seconds":1.25,"strike":0.55},"counter":{"stride":0.0,"seconds":1.5}}}"#,
        ).expect("the extras parse");
        let mut clips = Clips::default();
        clips.declare(&declared, 1.0);
        assert_eq!(clips.strike(Clip::Attack), Some(0.55));
        assert_eq!(clips.strike(Clip::Counter), None);
        assert_eq!(clips.strike(Clip::Frenzy), None);
    }

    #[test]
    fn a_lofted_gait_keeps_its_footfall_however_fast_the_ground() {
        for rate in [1.5, 2.0, 4.0] {
            let (real, grounded) = cycle(&lofted(), rate, 0.0005);
            assert!((real - 1.0).abs() < 0.01, "at x{rate} a cycle took {real}s, not the authored second");
            assert_eq!(grounded, rate, "at x{rate} a planted foot played at {grounded}");
        }
    }

    #[test]
    fn a_flight_never_stops() {
        for rate in [1.5, 2.0, 4.0, 16.0] {
            assert!(lofted().lope(rate, 0.3) > 0.0, "at x{rate} the flight stopped");
        }
    }

    #[test]
    fn a_flight_running_past_the_cycle_plays_on_into_the_next() {
        let wrapped = Stride { length: 2.0, seconds: 1.0, flights: vec![[0.8, 1.1]] };
        assert_eq!(wrapped.lope(2.0, 0.05), wrapped.lope(2.0, 0.9));
        assert_eq!(wrapped.lope(2.0, 0.5), 2.0);
    }

    #[test]
    fn slower_than_authored_or_without_flight_it_plays_at_the_rate() {
        assert_eq!(lofted().lope(0.6, 0.3), 0.6);
        let flat = Stride { flights: Vec::new(), ..lofted() };
        assert_eq!(flat.lope(3.0, 0.3), 3.0);
    }
}
