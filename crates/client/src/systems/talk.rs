//! What a hailed settler says aloud as it answers. The words are English
//! for `plugins::voices` to say in the settler's own tongue, and no player
//! reads them: what is wanted stands in signs on the panel (`settlers`),
//! and the voice says how the settler feels about it.

use bevy::prelude::*;
use common::building::{Fixture, Needs, Task, Wagon, Wants};
use common_bevy::{
    components::{look::Look, Actor},
    message::{Do, Event},
};
use rand::seq::IndexedRandom;
use voice::Mood;

use crate::{
    plugins::voices::Voiced,
    systems::settlers::{sends, Carted, Hailed},
};

/// Has the settler hailed say its answer as it comes, and fall silent as it
/// is let be.
pub fn answer(
    mut reader: MessageReader<Do>,
    hailed: Res<Hailed>,
    carted: Res<Carted>,
    player: Query<(), With<Actor>>,
    looks: Query<&Look>,
    mut before: Local<Option<Wants>>,
    mut voices: MessageWriter<Voiced>,
) {
    let answered = reader.read().filter(|said| matches!(said.event, Event::Wants { ent, .. } if player.contains(ent))).count() > 0;
    let wants = hailed.said.map(|(wants, _)| wants);
    if let Some(who) = hailed.settler {
        match &wants {
            Some(wants) if answered => {
                let (mood, lines) = lines(wants, carted.0.as_ref(), before.as_ref());
                let line = lines.choose(&mut rand::rng()).expect("there is always something to say").clone();
                if let Ok(&look) = looks.get(who) {
                    voices.write(Voiced::Say { at: Some(who), look, line, mood });
                }
            }
            None if before.is_some() => drop(voices.write(Voiced::Hush { at: Some(who) })),
            _ => {}
        }
    }
    *before = wants;
}

/// What a settler that `wants` this says, any one of them, and how. `before`
/// is what it wanted when it last spoke, none as it is hailed: it speaks
/// again only as a player hands something over.
fn lines(wants: &Wants, wagon: Option<&Wagon>, before: Option<&Wants>) -> (Mood, [String; 3]) {
    let given = before.is_some_and(|before| before.needs != wants.needs);
    // One at work waits for nothing, as its panel has it
    let lacks = lacking(if wants.busy { Needs::default() } else { wants.needs });
    if wagon.is_some_and(|wagon| wagon.away) {
        return (Mood::Weary, ["The road is shut. Where do we go now?".into(), "We can go no further, friend.".into(), "The way is blocked. Have you a map?".into()]);
    }
    match (given, lacks, wants.task) {
        (true, None, _) => (Mood::Pleased, ["Thank you, friend! That is all we need.".into(), "Wonderful! Now we can build.".into(), "Bless you, traveller! We have enough.".into()]),
        (true, Some(what), _) => (Mood::Pleased, [format!("Thank you! We still need {what}."), format!("That will help, friend. Have you more {what}?"), format!("Good! A little more {what}, and we can build.")]),
        (false, Some(what), Some(task)) => {
            let thing = thing(task);
            (Mood::Weary, [format!("We need more {what} for the {thing}."), format!("Have you any {what} to spare?"), format!("There is no {thing} without {what}...")])
        }
        (false, Some(what), None) => (Mood::Weary, [format!("We need more {what}."), format!("Have you any {what} to spare?"), format!("There is never enough {what}...")]),
        (false, None, _) if wagon.is_some_and(sends) => (Mood::Plain, ["The wagon is loaded. Where shall it go?".into(), "The horse is ready. Which road do we take?".into(), "Show me your map, friend.".into()]),
        (false, None, Some(Task::Clear)) => (Mood::Plain, ["The old ground must be cleared.".into(), "This has to come down.".into(), "Mind your head, friend!".into()]),
        (false, None, Some(task)) if wants.busy => {
            let thing = thing(task);
            (Mood::Plain, [format!("The {thing} will be done soon."), format!("I am building the {thing}."), "There is work to do, friend.".into()])
        }
        (false, None, Some(task)) => {
            let thing = thing(task);
            (Mood::Plain, [format!("Next we build the {thing}."), format!("We have all we need for the {thing}."), format!("Soon there will be a {thing} here.")])
        }
        (false, None, None) => (Mood::Pleased, ["Well met, traveller!".into(), "Good day to you, friend!".into(), "All is well here. Will you stay by the fire?".into()]),
    }
}

/// The material `needs` asks the most of.
fn lacking(needs: Needs) -> Option<&'static str> {
    let Needs { hide, wood, stone } = needs;
    [(hide, "hide"), (stone, "stone"), (wood, "wood")].into_iter().filter(|(count, _)| *count > 0).max_by_key(|(count, _)| *count).map(|(_, name)| name)
}

/// What a settler calls what it is at.
fn thing(task: Task) -> &'static str {
    match task {
        Task::Hearth => "hearth",
        Task::Clear => "ground",
        Task::Raise(fixture) => match fixture {
            Fixture::Tent => "tent",
            Fixture::Stakes => "wall",
            Fixture::Wagon => "wagon",
            Fixture::Post => "post",
            Fixture::Storehouse => "storehouse",
            Fixture::Pavilion => "pavilion",
            Fixture::House => "house",
            Fixture::Tenement => "tenement",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::components::position::Position;

    fn mood(wants: Wants, wagon: Option<&Wagon>, before: Option<&Wants>) -> Mood {
        lines(&wants, wagon, before).0
    }

    #[test]
    fn a_settler_is_weary_of_wanting_and_pleased_to_be_given() {
        let short = Wants { task: Some(Task::Raise(Fixture::Stakes)), needs: Needs { hide: 0, wood: 9, stone: 2 }, ..default() };
        let less = Wants { needs: Needs { wood: 1, ..Needs::default() }, ..short };
        let none = Wants { needs: Needs::default(), ..short };
        assert_eq!(mood(short, None, None), Mood::Weary);
        assert_eq!(mood(short, None, Some(&short)), Mood::Weary, "nothing was handed over");
        assert_eq!(mood(less, None, Some(&short)), Mood::Pleased);
        assert_eq!(mood(none, None, Some(&short)), Mood::Pleased);
        assert_eq!(mood(Wants { busy: true, ..short }, None, None), Mood::Plain, "one at work waits for nothing");
        assert_eq!(mood(Wants::default(), Some(&Wagon { away: true, ..default() }), None), Mood::Weary);
    }

    /// It speaks as it answers and no more while it stands there, and is
    /// silent once it is let be.
    #[test]
    fn a_settler_speaks_as_it_answers() {
        let mut app = App::new();
        app.add_message::<Do>().add_message::<Voiced>().init_resource::<Hailed>().init_resource::<Carted>().add_systems(Update, answer);
        let player = app.world_mut().spawn(Actor).id();
        let who = app.world_mut().spawn(Look::default()).id();
        let said = |app: &mut App| {
            app.update();
            app.world_mut().resource_mut::<Messages<Voiced>>().drain().collect::<Vec<_>>()
        };
        app.world_mut().resource_mut::<Hailed>().settler = Some(who);
        assert!(said(&mut app).is_empty(), "hailed and not yet answered");
        app.world_mut().resource_mut::<Hailed>().said = Some((Wants::default(), Position::default()));
        app.world_mut().write_message(Do { event: Event::Wants { ent: player, wants: Some(Wants::default()) } });
        assert!(matches!(&said(&mut app)[..], [Voiced::Say { at: Some(by), .. }] if *by == who));
        assert!(said(&mut app).is_empty());
        app.world_mut().resource_mut::<Hailed>().said = None;
        assert_eq!(said(&mut app), [Voiced::Hush { at: Some(who) }]);
        assert!(said(&mut app).is_empty());
    }

    #[test]
    fn it_asks_for_what_it_lacks_most() {
        assert_eq!(lacking(Needs { hide: 1, wood: 9, stone: 2 }), Some("wood"));
        assert_eq!(lacking(Needs { hide: 4, wood: 0, stone: 2 }), Some("hide"));
        assert_eq!(lacking(Needs::default()), None);
    }
}
