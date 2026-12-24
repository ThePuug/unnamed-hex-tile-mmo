//! What is cried out in a fight, by whoever has a look and so a voice: at a
//! blow struck or taken, told from the events its sounds are
//! (`plugins::sfx`), and at a fall, from the mark it leaves on a body. A cry at every blow is soon a noise, so a light blow has
//! one now and then and a skill's always, and one hurt over and over cries
//! out at the first and again only after a while.

use std::{collections::{HashMap, HashSet}, time::Duration};

use bevy::prelude::*;
use common_bevy::{
    components::look::Look,
    message::{AbilityType, Do, Event, Outcome},
};
use rand::Rng;
use voice::Cry;

use crate::{components::DeathMarker, plugins::voices::Voiced};

/// The least time between two cries of one actor's.
const BREATH: Duration = Duration::from_millis(350);

/// The least time between two at blows it takes.
const SORE: Duration = Duration::from_millis(1500);

/// What one who uses `ability` cries out as it is struck, and how often;
/// none for what strikes no blow.
fn struck(ability: AbilityType) -> Option<(Cry, f64)> {
    match ability {
        AbilityType::AutoAttack | AbilityType::Cut | AbilityType::Backcut => Some((Cry::Strike, 0.25)),
        AbilityType::Cleave => Some((Cry::Strike, 0.5)),
        ability if ability.strikes() => Some((Cry::Heave, 1.0)),
        _ => None,
    }
}

/// When an actor last cried out, and when at a blow it took.
#[derive(Default)]
pub struct Cried {
    last: Option<Duration>,
    hurt: Option<Duration>,
}

/// Has each fighter cry out at what this frame tells of it, once: at the
/// greatest thing where there are several.
pub fn cry(
    mut reader: MessageReader<Do>,
    fallen: Query<Entity, Added<DeathMarker>>,
    looks: Query<&Look>,
    time: Res<Time<Real>>,
    mut cried: Local<HashMap<Entity, Cried>>,
    mut voices: MessageWriter<Voiced>,
) {
    let mut out: HashMap<Entity, Cry> = HashMap::new();
    let mut at = |ent: Entity, cry: Cry| {
        out.entry(ent).and_modify(|was| *was = cry.max(*was)).or_insert(cry);
    };
    // A blow is told once for each it lands on, and is struck once
    let mut blows = HashSet::new();
    for Do { event } in reader.read() {
        let Event::Resolved { ent, ability, target, damage, outcome, dot: false } = *event else { continue };
        if matches!(outcome, Outcome::Landed | Outcome::Blocked | Outcome::Missed) && blows.insert(ent) {
            if let Some((cry, _)) = struck(ability).filter(|&(_, often)| rand::rng().random_bool(often)) {
                at(ent, cry);
            }
        }
        if let Some(target) = target.filter(|_| outcome == Outcome::Landed && damage > 0.0) {
            at(target, Cry::Hurt);
        }
    }
    fallen.iter().for_each(|ent| at(ent, Cry::Fall));
    if out.is_empty() {
        return;
    }
    cried.retain(|&ent, _| looks.contains(ent));
    let now = time.elapsed();
    let since = |then: Option<Duration>, least: Duration| then.is_none_or(|then| now - then >= least);
    for (ent, cry) in out {
        let Ok(&look) = looks.get(ent) else { continue };
        let was = cried.entry(ent).or_default();
        let hurt = cry == Cry::Hurt;
        if cry != Cry::Fall && !(since(was.last, BREATH) && (!hurt || since(was.hurt, SORE))) {
            continue;
        }
        was.last = Some(now);
        if hurt {
            was.hurt = Some(now);
        }
        voices.write(Voiced::Cry { at: Some(ent), look, cry });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fight {
        app: App,
        fighters: [Entity; 3],
    }

    impl Fight {
        fn new() -> Self {
            let mut app = App::new();
            app.add_message::<Do>().add_message::<Voiced>().init_resource::<Time<Real>>().add_systems(Update, cry);
            let fighters = std::array::from_fn(|_| app.world_mut().spawn(Look::default()).id());
            Fight { app, fighters }
        }

        /// What is cried out, and by whom, at `events` told `after` the last.
        fn at(&mut self, after: Duration, events: &[Event]) -> Vec<(Entity, Cry)> {
            self.app.world_mut().resource_mut::<Time<Real>>().advance_by(after);
            for event in events {
                self.app.world_mut().write_message(Do { event: event.clone() });
            }
            self.app.update();
            let said = self.app.world_mut().resource_mut::<Messages<Voiced>>().drain().collect::<Vec<_>>();
            let mut cries: Vec<_> = said.into_iter().map(|said| match said {
                Voiced::Cry { at: Some(at), cry, .. } => (at, cry),
                said => panic!("{said:?}"),
            }).collect();
            cries.sort_by_key(|(ent, _)| self.fighters.iter().position(|one| one == ent));
            cries
        }
    }

    fn lands(ent: Entity, target: Entity) -> Event {
        Event::Resolved { ent, ability: AbilityType::Overpower, target: Some(target), damage: 9.0, outcome: Outcome::Landed, dot: false }
    }

    #[test]
    fn a_blow_on_several_is_cried_out_once_by_its_striker_and_by_each_it_hurts() {
        let mut fight = Fight::new();
        let [striker, one, other] = fight.fighters;
        let cries = fight.at(SORE, &[lands(striker, one), lands(striker, other)]);
        assert_eq!(cries, [(striker, Cry::Heave), (one, Cry::Hurt), (other, Cry::Hurt)]);
    }

    #[test]
    fn one_hurt_over_and_over_cries_out_again_after_a_while() {
        let mut fight = Fight::new();
        let [striker, one, _] = fight.fighters;
        let mut hurt = |after| fight.at(after, &[lands(striker, one)]).contains(&(one, Cry::Hurt));
        assert!(hurt(SORE));
        assert!(!hurt(SORE / 3) && !hurt(SORE / 3));
        assert!(hurt(SORE / 3));
    }

    #[test]
    fn the_blow_that_fells_one_is_cried_out_as_a_fall() {
        let mut fight = Fight::new();
        let [striker, one, _] = fight.fighters;
        fight.app.world_mut().entity_mut(one).insert(DeathMarker { death_time: common_bevy::moment::Moment::ZERO });
        assert_eq!(fight.at(SORE, &[lands(striker, one)]), [(striker, Cry::Heave), (one, Cry::Fall)]);
        assert!(fight.at(SORE, &[]).is_empty(), "it falls once");
    }

    #[test]
    fn what_has_no_voice_and_what_is_no_blow_is_silent() {
        let mut fight = Fight::new();
        let [striker, one, _] = fight.fighters;
        let beast = fight.app.world_mut().spawn_empty().id();
        assert_eq!(fight.at(SORE, &[lands(beast, one)]), [(one, Cry::Hurt)]);
        let Event::Resolved { ent, ability, target, damage, outcome, .. } = lands(striker, one) else { unreachable!() };
        assert!(fight.at(SORE, &[Event::Resolved { ent, ability, target, damage, outcome, dot: true }]).is_empty(), "a wound's tick");
        for (ability, outcome) in [(AbilityType::Vigil, Outcome::Landed), (AbilityType::Overpower, Outcome::Interrupted), (AbilityType::Overpower, Outcome::Cancelled)] {
            assert!(fight.at(SORE, &[Event::Resolved { ent, ability, target: None, damage: 0.0, outcome, dot: false }]).is_empty(), "{ability:?} {outcome:?}");
        }
    }
}
