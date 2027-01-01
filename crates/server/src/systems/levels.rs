//! Levels: the experience a player earns, and its rise by it.
//!
//! Whatever pays a player experience says so by an [`Earned`], and [`raise`] alone
//! gives it: a second way to it would know nothing of the last level, of who is to
//! be told and of what is kept. For now only a fight pays. Unbuilt: quests and
//! professions, which the climb is long enough to leave room for.
//!
//! A kill pays by its creature's level, less the further under the player that
//! stood and more the further over, and nothing past either bound
//! (`Setting::ExperienceBelow`, `Setting::ExperienceAbove`). Those who fought it
//! share what it pays evenly, as they do what it leaves (`loot`), so a group earns
//! no more by a kill than one alone, and no less.

use bevy::prelude::*;
use combat::landing::Fought;
use common_bevy::{
    components::{
        entity_type::{actor::ActorIdentity, EntityType},
        ActorAttributes, Experience,
    },
    message::{Component, Do, Event},
    settings::{Setting, Settings},
    systems::combat::damage::level_factor,
    tuning::Tuning,
};

use crate::systems::characters::Character;

/// What a kill pays a player of its own level: so much, and so much more a level.
const KILL: u32 = 50;
const KILL_A_LEVEL: u32 = 10;

/// A player earned so many points of experience.
#[derive(Message, Clone, Copy, Debug)]
pub struct Earned {
    pub who: Entity,
    pub points: u32,
}

/// The points killing a creature of level `theirs` pays a player of level `own`
/// that fought it alone; none past the bounds. What a level gives is given twice in
/// a fight, on what each lands on the other, so the odds go by its square, and a
/// kill is worth what it was harder by, short of twice.
fn worth(tuning: &Tuning, settings: &Settings, theirs: u32, own: u32) -> f32 {
    let gap = theirs as i32 - own as i32;
    if !(-settings.get(Setting::ExperienceBelow)..=settings.get(Setting::ExperienceAbove)).contains(&gap) {
        return 0.0;
    }
    let odds = level_factor(tuning, theirs, own).powi(2);
    (KILL + KILL_A_LEVEL * theirs) as f32 * 2.0 * odds / (1.0 + odds)
}

/// Where a player of `level` with `experience` stands once it has earned `points`
/// more: over as many levels as that carries it, and no further than the last.
fn risen(level: u32, experience: Experience, points: u32, settings: &Settings) -> (u32, Experience) {
    let (mut level, mut left) = (level, experience.0.saturating_add(points));
    while let Some(needed) = Experience::needed(level, settings) {
        if left < needed {
            return (level, Experience(left));
        }
        (level, left) = (level + 1, left - needed);
    }
    (level, Experience::default())
}

/// Whether a death of `kind` pays those who fought it: whatever fights does, and a
/// nest.
fn pays(kind: ActorIdentity) -> bool {
    kind.fights_as().is_some() || matches!(kind, ActorIdentity::Nest(_))
}

/// Pays each player who fought what died its share of it ([`Fought`]), by its own
/// level, and a point at the least of what pays it anything.
pub fn pay(
    mut died: MessageReader<Do>,
    mut earned: MessageWriter<Earned>,
    runtime: Res<combat::RunTime>,
    time: Res<Time>,
    (tuning, settings): (Res<Tuning>, Res<Settings>),
    fallen: Query<(&EntityType, &ActorAttributes, &Fought), Without<Character>>,
    players: Query<&ActorAttributes, With<Character>>,
) {
    for message in died.read() {
        let Do { event: Event::Despawn { ent, died: true } } = message else { continue };
        let Ok((EntityType::Actor(actor), theirs, fought)) = fallen.get(*ent) else { continue };
        if !pays(actor.identity) {
            continue;
        }
        let fighters: Vec<(Entity, u32)> = fought.by(runtime.now(&time)).filter_map(|who| Some((who, players.get(who).ok()?.total_level()))).collect();
        for &(who, own) in &fighters {
            let worth = worth(&tuning, &settings, theirs.total_level(), own);
            if worth > 0.0 {
                earned.write(Earned { who, points: ((worth / fighters.len() as f32).round() as u32).max(1) });
            }
        }
    }
}

/// Gives each player what it earned, and raises those it carries over a level: each
/// keeps its build, with one more step to place, and everyone that sees it is told.
/// One at the last level earns nothing.
pub fn raise(mut earned: MessageReader<Earned>, mut writer: MessageWriter<Do>, settings: Res<Settings>, mut players: Query<(&mut ActorAttributes, &mut Experience), With<Character>>) {
    for &Earned { who, points } in earned.read() {
        let Ok((mut attrs, mut experience)) = players.get_mut(who) else { continue };
        let own = attrs.total_level();
        if Experience::needed(own, &settings).is_none() {
            continue;
        }
        let (level, now) = risen(own, *experience, points, &settings);
        experience.set_if_neq(now);
        if level > own {
            info!("level: {who} is level {level}");
            *attrs = attrs.at_level(level);
            writer.write(Do { event: Event::Incremental { ent: who, component: Component::Attributes(*attrs) } });
        }
        writer.write(Do { event: Event::Experience { ent: who, experience: now, earned: points } });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systems::dens::{each_at, together};
    use common_bevy::{
        archetype::EnemyArchetype,
        components::{entity_type::actor::{ActorImpl, Approach, Origin, Resilience}, Attribute},
        moment::Moment,
    };

    /// A harder creature pays more, up to the bound over a player, and nothing pays
    /// past either.
    #[test]
    fn a_kill_pays_by_its_level_and_only_within_the_bounds() {
        let (tuning, settings) = (Tuning::DEFAULT, Settings::default());
        let own = 20;
        let (least, most) = (own - settings.get(Setting::ExperienceBelow) as u32, own + settings.get(Setting::ExperienceAbove) as u32);
        let paid: Vec<f32> = (1..=60).map(|theirs| worth(&tuning, &settings, theirs, own)).collect();
        for (theirs, &worth) in (1..=60).zip(&paid) {
            assert_eq!(worth > 0.0, (least..=most).contains(&theirs), "a creature of level {theirs} pays {worth}");
        }
        assert!(paid[least as usize - 1..most as usize].windows(2).all(|pair| pair[0] < pair[1]), "{paid:?}");
        assert!(worth(&tuning, &settings, 5, 5) < worth(&tuning, &settings, 6, 6), "an even kill pays more a level up");
    }

    /// Every herd of a player's own country pays it, the largest too.
    #[test]
    fn whatever_goes_together_in_ones_own_country_pays() {
        let (tuning, settings) = (Tuning::DEFAULT, Settings::default());
        for country in 1..=Experience::CAP as u8 {
            for many in 1..=together(country).min(5) {
                assert!(worth(&tuning, &settings, each_at(country, many) as u32, country as u32) > 0.0, "{many} in country {country}");
            }
        }
    }

    /// Each level is more even kills than the last, and not only more points.
    #[test]
    fn each_level_is_longer_than_the_last() {
        let (tuning, settings) = (Tuning::DEFAULT, Settings::default());
        let kills: Vec<f32> = (1..Experience::CAP).map(|level| Experience::needed(level, &settings).unwrap() as f32 / worth(&tuning, &settings, level, level)).collect();
        assert!(kills.windows(2).all(|pair| pair[0] < pair[1]), "{kills:?}");
    }

    /// What is earned past a level counts toward the next, a great deal carries a
    /// player over several, and nothing is earned past the last.
    #[test]
    fn a_player_rises_by_what_it_earns_and_no_further_than_the_last() {
        let settings = Settings::default();
        let needed = |level: u32| Experience::needed(level, &settings).unwrap();
        assert_eq!(risen(3, Experience(5), needed(3) - 6, &settings), (3, Experience(needed(3) - 1)));
        assert_eq!(risen(3, Experience(5), needed(3), &settings), (4, Experience(5)));
        assert_eq!(risen(3, Experience(0), needed(3) + needed(4) + 7, &settings), (5, Experience(7)));
        assert_eq!(risen(Experience::CAP - 1, Experience(0), u32::MAX, &settings), (Experience::CAP, Experience(0)));
        assert_eq!(risen(Experience::CAP, Experience(0), 50, &settings), (Experience::CAP, Experience(0)));
    }

    /// Two that fought a creature each have half of what it pays them, one that
    /// stood by has none of it, and one it carries over a level keeps its build.
    #[test]
    fn those_who_fought_share_a_kill_and_one_by_does_not() {
        let mut app = App::new();
        app.add_message::<Do>().add_message::<Earned>().init_resource::<Time>().init_resource::<combat::RunTime>().init_resource::<Tuning>().init_resource::<Settings>();
        app.add_systems(Update, (pay, raise).chain());
        let (tuning, settings) = (Tuning::DEFAULT, Settings::default());
        let character = |n: u8| Character(common::network::Identity::Key([n; 16]));
        let build = ActorAttributes::in_one(Attribute::Power, 4);
        let near = Experience::needed(4, &settings).unwrap() - 1;
        let [one, other, by] = [1, 2, 3].map(|n| app.world_mut().spawn((character(n), build, Experience(if n == 2 { near } else { 0 }))).id());
        let kind = |identity| EntityType::Actor(ActorImpl { origin: Origin::Evolved, approach: Approach::Direct, resilience: Resilience::Vital, identity });
        let mut of = |identity| {
            let mut fought = Fought::default();
            fought.with(one, Moment::ZERO);
            fought.with(other, Moment::ZERO);
            app.world_mut().spawn((kind(identity), ActorAttributes::default().at_level(4), fought)).id()
        };
        let (creature, settler) = (of(ActorIdentity::Npc(EnemyArchetype::Berserker)), of(ActorIdentity::Settler(default())));
        for ent in [creature, settler] {
            app.world_mut().write_message(Do { event: Event::Despawn { ent, died: true } });
        }
        app.update();
        let stands = |app: &App, ent: Entity| (app.world().get::<ActorAttributes>(ent).unwrap().total_level(), *app.world().get::<Experience>(ent).unwrap());
        let half = (worth(&tuning, &settings, 4, 4) / 2.0).round() as u32;
        assert_eq!(stands(&app, one), (4, Experience(half)));
        assert_eq!(stands(&app, other), (5, Experience(half - 1)));
        assert_eq!(stands(&app, by), (4, Experience(0)));
        let rose = app.world().get::<ActorAttributes>(other).unwrap();
        assert_eq!((rose.pairs(), ActorAttributes::unplaced(&rose.pairs(), 5)), (build.pairs(), 1), "its build is as it was, a step more to place");
    }
}
