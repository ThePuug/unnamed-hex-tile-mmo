//! What is said aloud and cried out: a line of English in the tongue of
//! whoever says it, or a cry of its people's, in the voice its look has
//! (`voice`), made off the main thread as it is
//! asked for and heard from the speaker as it goes.
//!
//! Whatever has someone speak writes a [`Voiced`]. An actor says or cries
//! one thing at a time, a new one cutting the last short, and is cut short
//! with the actor. The line is heard and never shown: the English is what it is made
//! from, not what it says to a player.

use bevy::{
    audio::{SpatialScale, Volume},
    prelude::*,
    tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task},
};
use common_bevy::components::look::{Look, STEPS};
use voice::{Cry, Mood, Tongue, Traits, Voice};

use crate::plugins::{music::take::Take, settings::AudioSettings, sfx};

pub struct VoicesPlugin;

impl Plugin for VoicesPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Voiced>();
        app.add_systems(Update, (speak, sound, level).chain());
    }
}

/// One of `look` says `line`, or lets out `cry`, or falls silent: heard from the actor `at`,
/// or with none as the interface is, where there is one such voice and it
/// is whole whatever the player's volume for voices: a voice is being
/// chosen by it.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum Voiced {
    Say { at: Option<Entity>, look: Look, line: String, mood: Mood },
    Cry { at: Option<Entity>, look: Look, cry: Cry },
    Hush { at: Option<Entity> },
}

/// How long a line cut short takes to fall silent, seconds: cut at once it
/// clicks.
const FADE: f32 = 0.08;

/// A line or a cry, the child of the actor it is of: being made, and then
/// heard.
#[derive(Component)]
struct Line {
    at: Option<Entity>,
    making: Option<Task<Vec<[f32; 2]>>>,
}

impl Line {
    /// How loud it is of what it was made at.
    fn gain(&self, audio: &AudioSettings) -> f32 {
        if self.at.is_some() { audio.voices.gain() } else { 1.0 }
    }
}

/// A line cut short, and the seconds it has left.
#[derive(Component)]
struct Fading(f32);

/// The tongue one of `look` speaks, and its voice; none of a people with no
/// tongue.
fn speaker(look: &Look) -> Option<(&'static Tongue, Voice)> {
    let tongue = Tongue::of(look.people.declared().name)?;
    // In the order of `look::Trait::ALL`
    let [pitch, breath, pace, lilt] = look.voice.map(|steps| steps as f32 / STEPS as f32);
    Some((tongue, Voice::of(tongue, Traits { pitch, breath, pace, lilt })))
}

fn speak(mut commands: Commands, mut asked: MessageReader<Voiced>, lines: Query<(Entity, &Line), Without<Fading>>) {
    for ask in asked.read() {
        let (Voiced::Say { at, .. } | Voiced::Cry { at, .. } | Voiced::Hush { at }) = *ask;
        for (ent, _) in lines.iter().filter(|(_, line)| line.at == at) {
            commands.entity(ent).try_insert(Fading(FADE));
        }
        let (Voiced::Say { look, .. } | Voiced::Cry { look, .. }) = ask else { continue };
        let Some((tongue, voice)) = speaker(look) else { continue };
        let (ask, take) = (ask.clone(), rand::random());
        let making = AsyncComputeTaskPool::get().spawn(async move {
            match ask {
                Voiced::Say { line, mood, .. } => voice::say(&line, tongue, &voice, mood, take),
                Voiced::Cry { cry, .. } => voice::cry(cry, tongue, &voice, take),
                Voiced::Hush { .. } => Vec::new(),
            }
        });
        let mut line = commands.spawn((Line { at, making: Some(making) }, Transform::default()));
        if let Some(actor) = at {
            line.insert(ChildOf(actor));
        }
    }
}

/// Plays each line as soon as it is made.
fn sound(mut commands: Commands, mut takes: ResMut<Assets<Take>>, audio: Res<AudioSettings>, mut lines: Query<(Entity, &mut Line), Without<Fading>>) {
    for (ent, mut line) in &mut lines {
        let Some(said) = line.making.as_mut().and_then(|making| block_on(future::poll_once(making))) else { continue };
        line.making = None;
        if said.is_empty() {
            commands.entity(ent).try_despawn();
            continue;
        }
        let mut settings = PlaybackSettings::DESPAWN.with_volume(Volume::Linear(line.gain(&audio)));
        if line.at.is_some() {
            settings = settings.with_spatial(true).with_spatial_scale(SpatialScale::new(1.0 / sfx::FULL_WITHIN));
        }
        commands.entity(ent).try_insert((AudioPlayer(takes.add(Take::new(said))), settings));
    }
}

/// Holds each line at the player's volume for voices, and takes one cut
/// short down from it to nothing.
fn level(
    mut commands: Commands,
    time: Res<Time<Real>>,
    audio: Res<AudioSettings>,
    mut lines: Query<(Entity, &Line, Option<&mut Fading>, Option<&mut SpatialAudioSink>, Option<&mut AudioSink>)>,
) {
    for (ent, line, fading, placed, plain) in &mut lines {
        let left = fading.map(|mut fading| {
            fading.0 -= time.delta_secs();
            fading.0 / FADE
        });
        // One not yet heard has nothing to take down
        let heard = placed.is_some() || plain.is_some();
        if left.is_some_and(|left| left <= 0.0 || !heard) {
            commands.entity(ent).try_despawn();
            continue;
        }
        let volume = Volume::Linear(line.gain(&audio) * left.unwrap_or(1.0));
        if let Some(mut sink) = placed {
            sink.set_volume(volume);
        }
        if let Some(mut sink) = plain {
            sink.set_volume(volume);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::components::look::{People, Trait};

    #[test]
    fn every_people_has_a_tongue() {
        for people in common::look::PEOPLES {
            assert!(Tongue::of(people.name).is_some(), "{}", people.name);
        }
    }

    /// Every step of every trait is another voice.
    #[test]
    fn whatever_is_chosen_of_a_voice_changes_it() {
        for people in People::all() {
            let plain = speaker(&Look::plain(people)).unwrap().1;
            for at in 0..Trait::ALL.len() {
                let mut look = Look::plain(people);
                look.voice[at] = 1;
                assert_ne!(speaker(&look).unwrap().1, plain, "{:?}", Trait::ALL[at]);
            }
        }
    }

    fn app() -> (App, Entity) {
        AsyncComputeTaskPool::get_or_init(Default::default);
        let mut app = App::new();
        app.add_plugins(VoicesPlugin).init_resource::<Time<Real>>().init_resource::<AudioSettings>().init_resource::<Assets<Take>>();
        let who = app.world_mut().spawn(Transform::default()).id();
        (app, who)
    }

    fn say(app: &mut App, at: Option<Entity>, line: &str) {
        app.world_mut().write_message(Voiced::Say { at, look: Look::default(), line: line.into(), mood: Mood::Plain });
        app.update();
        app.update();
    }

    fn lines(app: &mut App) -> usize {
        app.world_mut().query::<&Line>().iter(app.world()).count()
    }

    #[test]
    fn each_says_one_line_at_a_time() {
        let (mut app, who) = app();
        for (at, said) in [(Some(who), 1), (None, 2)] {
            for line in ["We need more wood.", "Well met!"] {
                say(&mut app, at, line);
                assert_eq!(lines(&mut app), said, "{at:?} {line}");
            }
        }
        for (at, left) in [(Some(who), 1), (None, 0)] {
            app.world_mut().write_message(Voiced::Hush { at });
            app.update();
            app.update();
            assert_eq!(lines(&mut app), left);
        }
    }

    /// With voices turned off, one being chosen is heard all the same.
    #[test]
    fn a_voice_being_chosen_is_heard_at_any_volume() {
        let off = AudioSettings { voices: 0.into(), ..default() };
        let gain = |at| Line { at, making: None }.gain(&off);
        assert_eq!((gain(Some(Entity::PLACEHOLDER)), gain(None)), (0.0, 1.0));
    }

    #[test]
    fn a_line_goes_with_its_speaker() {
        let (mut app, who) = app();
        say(&mut app, Some(who), "Well met!");
        assert_eq!(lines(&mut app), 1);
        app.world_mut().despawn(who);
        app.update();
        assert_eq!(lines(&mut app), 0);
    }
}
