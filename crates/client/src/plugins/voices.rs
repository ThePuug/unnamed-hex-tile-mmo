//! What is said aloud: a line of English in the tongue of whoever says it
//! (`voice`), made off the main thread as it is asked for and heard from
//! the speaker as it goes.
//!
//! Whatever has an actor speak writes a [`Voiced`]. An actor says one line
//! at a time, a new one cutting the last short, and is cut short with the
//! actor. The line is heard and never shown: the English is what it is made
//! from, not what it says to a player.

use bevy::{
    audio::{SpatialScale, Volume},
    prelude::*,
    tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task},
};
use common_bevy::components::look::Look;
use voice::{Mood, Tongue, Voice};

use crate::plugins::{music::take::Take, settings::AudioSettings, sfx};

pub struct VoicesPlugin;

impl Plugin for VoicesPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Voiced>();
        app.add_systems(Update, (speak, sound, level).chain());
    }
}

/// `who` says `line`, or falls silent. One with no look, or of a people
/// with no tongue, says nothing.
#[derive(Message, Clone, Debug, PartialEq)]
pub enum Voiced {
    Say { who: Entity, line: String, mood: Mood },
    Hush { who: Entity },
}

/// How long a line cut short takes to fall silent, seconds: cut at once it
/// clicks.
const FADE: f32 = 0.08;

/// A line, the child of who says it: being made, and then heard.
#[derive(Component)]
struct Line {
    making: Option<Task<Vec<[f32; 2]>>>,
}

/// A line cut short, and the seconds it has left.
#[derive(Component)]
struct Fading(f32);

/// The tongue one of `look` speaks, and the voice it has for as long as it
/// looks so.
fn speaker(look: &Look) -> Option<(&'static Tongue, Voice)> {
    let tongue = Tongue::of(look.people.declared().name)?;
    let parts = [look.face, look.build, look.skin, look.iris, look.dye].into_iter().chain(look.slides.map(|slide| slide as u8));
    let seed = parts.fold(0u64, |seed, part| seed.wrapping_mul(257).wrapping_add(part as u64));
    Some((tongue, Voice::drawn(tongue, seed)))
}

fn speak(mut commands: Commands, mut asked: MessageReader<Voiced>, lines: Query<(Entity, &ChildOf), (With<Line>, Without<Fading>)>, looks: Query<&Look>) {
    for ask in asked.read() {
        let (Voiced::Say { who, .. } | Voiced::Hush { who }) = *ask;
        for (line, _) in lines.iter().filter(|(_, of)| of.parent() == who) {
            commands.entity(line).try_insert(Fading(FADE));
        }
        let Voiced::Say { line, mood, .. } = ask else { continue };
        let Some((tongue, voice)) = looks.get(who).ok().and_then(speaker) else { continue };
        let (line, mood, take) = (line.clone(), *mood, rand::random());
        let making = AsyncComputeTaskPool::get().spawn(async move { voice::say(&line, tongue, &voice, mood, take) });
        commands.spawn((Line { making: Some(making) }, Transform::default(), ChildOf(who)));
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
        let settings = PlaybackSettings::DESPAWN.with_volume(Volume::Linear(audio.voices.gain())).with_spatial(true).with_spatial_scale(SpatialScale::new(1.0 / sfx::FULL_WITHIN));
        commands.entity(ent).try_insert((AudioPlayer(takes.add(Take::new(said))), settings));
    }
}

/// Holds each line at the player's volume for voices, and takes one cut
/// short down from it to nothing.
fn level(mut commands: Commands, time: Res<Time<Real>>, audio: Res<AudioSettings>, mut lines: Query<(Entity, Option<&mut Fading>, Option<&mut SpatialAudioSink>), With<Line>>) {
    for (ent, fading, sink) in &mut lines {
        let left = fading.map(|mut fading| {
            fading.0 -= time.delta_secs();
            fading.0 / FADE
        });
        match sink {
            Some(mut sink) if left.is_none_or(|left| left > 0.0) => sink.set_volume(Volume::Linear(audio.voices.gain() * left.unwrap_or(1.0))),
            // One not yet heard has nothing to take down
            _ if left.is_some() => commands.entity(ent).try_despawn(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_people_has_a_tongue() {
        for people in common::look::PEOPLES {
            assert!(Tongue::of(people.name).is_some(), "{}", people.name);
        }
    }

    fn app() -> (App, Entity) {
        AsyncComputeTaskPool::get_or_init(Default::default);
        let mut app = App::new();
        app.add_plugins(VoicesPlugin).init_resource::<Time<Real>>().init_resource::<AudioSettings>().init_resource::<Assets<Take>>();
        let who = app.world_mut().spawn((Transform::default(), Look::default())).id();
        (app, who)
    }

    fn lines(app: &mut App) -> usize {
        app.world_mut().query::<&Line>().iter(app.world()).count()
    }

    #[test]
    fn one_line_is_said_at_a_time() {
        let (mut app, who) = app();
        for line in ["We need more wood.", "Well met!"] {
            app.world_mut().write_message(Voiced::Say { who, line: line.into(), mood: Mood::Plain });
            app.update();
            app.update();
            assert_eq!(lines(&mut app), 1, "{line}");
        }
        app.world_mut().write_message(Voiced::Hush { who });
        app.update();
        app.update();
        assert_eq!(lines(&mut app), 0);
    }

    #[test]
    fn a_line_goes_with_its_speaker() {
        let (mut app, who) = app();
        app.world_mut().write_message(Voiced::Say { who, line: "Well met!".into(), mood: Mood::Plain });
        app.update();
        assert_eq!(lines(&mut app), 1);
        app.world_mut().despawn(who);
        app.update();
        assert_eq!(lines(&mut app), 0);
    }
}
