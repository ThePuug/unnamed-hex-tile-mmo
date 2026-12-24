//! What warns the player of a blow: the body that winds it up. While one
//! would land on the player where it now stands, a line goes round the
//! striker, which flashes as a parry pressed would stop that blow and stays
//! white for as long as one would: a press on the white is never too early. Nothing is drawn on the
//! ground, and nothing of a blow bound for another: however many fight, only
//! those about to strike the player light up. A burst is no body's to warn of:
//! its ground is marked (`telegraph`), and no parry answers it.

use bevy::prelude::*;
use common_bevy::{
    components::{activation::Activating, behaviour::Side, heading::Heading, resources::Health, Loc},
    systems::{bodies::Held, targeting::Ground},
    tuning::Tuning,
};

use crate::{components::Viewed, plugins::cover::outline::{Line, Warned}};

/// Seconds the flash lasts, of the time the line is white.
const FLASH: f32 = 0.1;

/// The line round one whose blow has `left` seconds to run, against a parry
/// that stands for `parry` of them.
fn line(left: f32, parry: f32) -> Line {
    if left > parry {
        Line::Warns
    } else if left > parry - FLASH {
        Line::Flashes
    } else {
        Line::Strikes
    }
}

pub fn update(
    viewed: Query<(Entity, &Loc, &Side, &Health), With<Viewed>>,
    strikers: Query<(Entity, &Activating, &Loc, Option<&Heading>, &Side)>,
    held: Res<Held>,
    tuning: Res<Tuning>,
    server: Res<crate::resources::Server>,
    time: Res<Time>,
    mut warned: ResMut<Warned>,
) {
    let now = server.now(time.elapsed().as_millis());
    let warns = |(viewed, &at, side, health): (Entity, &Loc, &Side, &Health)| -> Vec<(Entity, Line)> {
        if health.state <= 0.0 {
            return Vec::new();
        }
        let mut warned: Vec<(Entity, Line)> = strikers.iter()
            .filter(|(.., theirs)| side.is_hostile_to(**theirs))
            .filter_map(|(striker, activating, &from, heading, &theirs)| {
                let activation = activating.0.filter(|activation| !activation.ability.bursts())?;
                let ground = Ground::of(activation.ability, std::iter::once(from), heading, &tuning)?;
                let lands = ground.covers(at) && held.hider(from, at, theirs, viewed).is_none();
                lands.then_some((striker, line(activation.left(now).as_secs_f32(), tuning.parry_secs)))
            })
            .collect();
        warned.sort_by_key(|&(striker, _)| striker);
        warned
    };
    let warns = Warned(viewed.single().ok().map_or(Vec::new(), warns));
    warned.set_if_neq(warns);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use common_bevy::{components::activation::Activation, message::AbilityType, moment::Moment};
    use qrz::Qrz;

    #[test]
    fn a_parry_pressed_on_the_white_stops_the_blow_and_one_before_it_does_not() {
        let parry = Tuning::DEFAULT.parry_secs;
        let lefts = || (0..200).rev().map(|tick| tick as f32 * 0.01);
        let turns = lefts().find(|&left| line(left, parry) != Line::Warns).unwrap();
        assert_eq!(line(turns, parry), Line::Flashes);
        for left in lefts() {
            assert_eq!(line(left, parry) != Line::Warns, left <= parry, "one pressed {left} before the blow stands for {parry}");
        }
        let lines: Vec<Line> = lefts().map(|left| line(left, parry)).collect();
        assert!(lines.is_sorted_by_key(|line| [Line::Warns, Line::Flashes, Line::Strikes].iter().position(|of| of == line)));
    }

    #[test]
    fn only_a_blow_that_would_land_on_the_player_warns_it() {
        let mut app = App::new();
        app.init_resource::<Time>().init_resource::<Held>().init_resource::<Tuning>().init_resource::<Warned>();
        let mut server = crate::resources::Server::default();
        server.sync(Moment::from_millis(10_000), 0);
        let now = server.now(0);
        app.insert_resource(server);
        app.add_systems(Update, update);
        let at = |q: i32| Loc::new(Qrz { q, r: 0, z: 1 });
        app.world_mut().spawn((Viewed, at(0), Side::PLAYERS, Health::full(100.0)));
        let toward = Heading::from_hex(Qrz { q: -1, r: 0, z: 0 });
        let mut winds = |q: i32, heading: Heading, left: f32| {
            let length = Duration::from_secs(2);
            let activation = Activation { ability: AbilityType::Bite, target: None, began: now + Duration::from_secs_f32(left) - length, length };
            app.world_mut().spawn((at(q), Side::WILD, heading, Activating(Some(activation)))).id()
        };
        let parry = Tuning::DEFAULT.parry_secs;
        let (far_off, at_hand) = (winds(1, toward, parry * 2.0), winds(1, toward, parry * 0.5));
        let _away = winds(1, toward.reversed(), parry);
        let _past = winds(3, toward, parry);
        app.update();
        let warned = &app.world().resource::<Warned>().0;
        assert_eq!(warned.len(), 2, "{warned:?}");
        assert!(warned.contains(&(far_off, Line::Warns)) && warned.contains(&(at_hand, Line::Strikes)));
    }
}
