//! What is cried out in a fight, by whoever has a look and so a voice: at a
//! great blow struck, at blows taken, told from the events its sounds are
//! (`plugins::sfx`), and at a fall, from the mark it leaves on a body. A cry
//! says that something happened, so it is seldom: a swing is silent, a blow
//! taken is cried out at once enough health has gone, and between any two
//! cries of one's own there is a rest, so none is cut short but by a fall.

use std::{collections::HashMap, time::Duration};

use bevy::prelude::*;
use common_bevy::{
    components::{look::Look, resources::Health},
    message::{AbilityType, Do, Event, Outcome},
    tuning::Tuning,
};
use voice::Cry;

use crate::{components::DeathMarker, plugins::voices::Voiced};

/// The least time from one cry of an actor's to its next, but its last.
const REST: Duration = Duration::from_secs(8);

/// The share of its health an actor loses to blows before it cries out at one.
const SORE: f32 = 0.2;

/// The shortest wind-up of a skill struck with all of one's strength, seconds:
/// a quick stab is over before a cry is.
const HEAVED: f32 = 0.5;

/// When an actor last cried out, and the share of its health blows have taken
/// since it did at one.
#[derive(Default)]
pub struct Cried {
    last: Option<Duration>,
    sore: f32,
}

/// Has each fighter cry out at what this frame tells of it, once: at the
/// greatest thing where there are several.
pub fn cry(
    mut reader: MessageReader<Do>,
    fallen: Query<Entity, Added<DeathMarker>>,
    voiced: Query<(&Look, &Health)>,
    tuning: Res<Tuning>,
    time: Res<Time<Real>>,
    mut cried: Local<HashMap<Entity, Cried>>,
    mut voices: MessageWriter<Voiced>,
) {
    // What has healed is forgotten before this frame's blows are read, which
    // its health may have in it already
    cried.retain(|&ent, was| {
        let Ok((_, health)) = voiced.get(ent) else { return false };
        was.sore = was.sore.min(1.0 - health.state / health.max);
        true
    });
    let mut out: HashMap<Entity, Cry> = HashMap::new();
    let mut at = |ent: Entity, cry: Cry| {
        out.entry(ent).and_modify(|was| *was = cry.max(*was)).or_insert(cry);
    };
    for Do { event } in reader.read() {
        let Event::Resolved { ent, ability, target, damage, outcome, dot: false } = *event else { continue };
        let struck = matches!(outcome, Outcome::Landed | Outcome::Blocked | Outcome::Missed);
        if struck && ability.strikes() && tuning.activation(ability) >= HEAVED {
            at(ent, Cry::Heave);
        }
        let Some(target) = target.filter(|_| outcome == Outcome::Landed && damage > 0.0) else { continue };
        let Ok((_, health)) = voiced.get(target) else { continue };
        let was = cried.entry(target).or_default();
        was.sore += damage / health.max;
        if was.sore >= SORE {
            at(target, Cry::Hurt);
        }
    }
    fallen.iter().for_each(|ent| at(ent, Cry::Fall));
    let now = time.elapsed();
    for (ent, cry) in out {
        let Ok((&look, _)) = voiced.get(ent) else { continue };
        let was = cried.entry(ent).or_default();
        if cry != Cry::Fall && was.last.is_some_and(|last| now - last < REST) {
            continue;
        }
        was.last = Some(now);
        if cry != Cry::Heave {
            was.sore = 0.0;
        }
        voices.write(Voiced::Cry { at: Some(ent), look, cry });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: f32 = 100.0;

    struct Fight {
        app: App,
        fighters: [Entity; 3],
    }

    impl Fight {
        fn new() -> Self {
            let mut app = App::new();
            app.add_message::<Do>().add_message::<Voiced>().init_resource::<Time<Real>>().insert_resource(Tuning::DEFAULT).add_systems(Update, cry);
            let fighters = std::array::from_fn(|_| app.world_mut().spawn((Look::default(), Health { state: WHOLE, max: WHOLE })).id());
            Fight { app, fighters }
        }

        /// What is cried out, and by whom, at `events` told `after` the last.
        fn at(&mut self, after: Duration, events: &[Event]) -> Vec<(Entity, Cry)> {
            self.app.world_mut().resource_mut::<Time<Real>>().advance_by(after);
            for event in events {
                self.app.world_mut().write_message(Do { event: event.clone() });
                if let Event::Resolved { target: Some(target), damage, .. } = *event {
                    self.app.world_mut().get_mut::<Health>(target).unwrap().state -= damage;
                }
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

    /// `ability` of `ent`'s taking `share` of `target`'s health.
    fn lands(ent: Entity, ability: AbilityType, target: Entity, share: f32) -> Event {
        Event::Resolved { ent, ability, target: Some(target), damage: share * WHOLE, outcome: Outcome::Landed, dot: false }
    }

    #[test]
    fn a_blow_on_several_is_cried_out_once_by_its_striker_and_by_each_it_hurts() {
        let mut fight = Fight::new();
        let [striker, one, other] = fight.fighters;
        let cries = fight.at(REST, &[one, other].map(|hit| lands(striker, AbilityType::Overpower, hit, SORE)));
        assert_eq!(cries, [(striker, Cry::Heave), (one, Cry::Hurt), (other, Cry::Hurt)]);
    }

    #[test]
    fn a_swing_is_silent() {
        let mut fight = Fight::new();
        let [striker, one, _] = fight.fighters;
        for blow in AbilityType::SWING {
            assert!(fight.at(REST, &[lands(striker, blow, one, SORE / 10.0)]).is_empty(), "{blow:?}");
        }
    }

    #[test]
    fn light_blows_are_cried_out_at_once_they_add_up() {
        let mut fight = Fight::new();
        let [striker, one, _] = fight.fighters;
        let mut hit = || fight.at(REST, &[lands(striker, AbilityType::Cut, one, SORE * 0.6)]);
        assert!(hit().is_empty());
        assert_eq!(hit(), [(one, Cry::Hurt)]);
        assert!(hit().is_empty(), "it starts over");
    }

    #[test]
    fn a_blow_healed_is_forgotten() {
        let mut fight = Fight::new();
        let [striker, one, _] = fight.fighters;
        for _ in 0..4 {
            assert!(fight.at(REST, &[lands(striker, AbilityType::Cut, one, SORE * 0.6)]).is_empty());
            fight.app.world_mut().get_mut::<Health>(one).unwrap().state = WHOLE;
            assert!(fight.at(REST, &[]).is_empty());
        }
    }

    #[test]
    fn one_rests_between_cries_and_keeps_its_hurt_for_after() {
        let mut fight = Fight::new();
        let [striker, one, _] = fight.fighters;
        assert_eq!(fight.at(REST, &[lands(one, AbilityType::Overpower, striker, 0.0)]), [(one, Cry::Heave)]);
        assert!(fight.at(REST / 2, &[lands(striker, AbilityType::Cut, one, SORE)]).is_empty());
        assert_eq!(fight.at(REST / 2, &[lands(striker, AbilityType::Cut, one, SORE / 10.0)]), [(one, Cry::Hurt)]);
    }

    #[test]
    fn the_blow_that_fells_one_is_cried_out_as_a_fall_whenever_it_comes() {
        let mut fight = Fight::new();
        let [striker, one, _] = fight.fighters;
        assert_eq!(fight.at(REST, &[lands(striker, AbilityType::Cut, one, SORE)]), [(one, Cry::Hurt)]);
        fight.app.world_mut().entity_mut(one).insert(DeathMarker { death_time: common_bevy::moment::Moment::ZERO });
        assert_eq!(fight.at(REST / 10, &[lands(striker, AbilityType::Cut, one, SORE)]), [(one, Cry::Fall)]);
        assert!(fight.at(REST, &[]).is_empty(), "it falls once");
    }

    #[test]
    fn what_has_no_voice_and_what_is_no_blow_is_silent() {
        let mut fight = Fight::new();
        let [striker, one, _] = fight.fighters;
        let beast = fight.app.world_mut().spawn(Health { state: WHOLE, max: WHOLE }).id();
        assert_eq!(fight.at(REST, &[lands(beast, AbilityType::Overpower, one, SORE)]), [(one, Cry::Hurt)]);
        let tick = Event::Resolved { ent: striker, ability: AbilityType::Overpower, target: Some(one), damage: SORE * WHOLE, outcome: Outcome::Landed, dot: true };
        assert!(fight.at(REST, &[tick]).is_empty(), "a wound's tick");
        for (ability, outcome) in [(AbilityType::Vigil, Outcome::Landed), (AbilityType::Overpower, Outcome::Interrupted), (AbilityType::Overpower, Outcome::Cancelled)] {
            assert!(fight.at(REST, &[Event::Resolved { ent: striker, ability, target: None, damage: 0.0, outcome, dot: false }]).is_empty(), "{ability:?} {outcome:?}");
        }
    }
}
