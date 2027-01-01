//! What is let out in a fight by whoever has a look. A great blow struck has
//! the breath driven out of its striker, a sound the same for all
//! (`plugins::sfx`), told from the wind-up, since it is under way as the blow
//! lands. At blows taken one cries out in its own voice, told from the events
//! a fight's sounds are, and at a fall, from the mark it leaves on a body. Each
//! says that something happened, so it is seldom: a swing is silent, a blow
//! taken is cried out at once enough health has gone, and between any two of
//! one's own there is a rest, so none is cut short but by a fall.

use std::{collections::HashMap, time::Duration};

use bevy::prelude::*;
use common_bevy::{
    components::{activation::Activating, look::Look, resources::Health},
    message::{AbilityType, Do, Event, Outcome, SkillKind},
    tuning::Tuning,
};
use voice::Cry;

use crate::{components::DeathMarker, plugins::{sfx::Play, voices::Voiced}, resources::Server};

/// The least time from one thing an actor lets out to its next, but its last.
const REST: Duration = Duration::from_secs(8);

/// The share of its health an actor loses to blows before it cries out at one.
const SORE: f32 = 0.2;

/// The shortest wind-up of a skill struck with all of one's strength, seconds:
/// a quick stab is over before a breath is.
const HEAVED: f32 = 0.5;

/// The same of a creature's own blow, every one of which winds up longer than
/// that.
const GREAT: f32 = 1.0;

/// Whether `ability` is struck with all of one's strength: a skill or a
/// creature's blow, never one of a player's swing.
fn heaved(ability: AbilityType, tuning: &Tuning) -> bool {
    let winds_up = tuning.activation(ability);
    match ability.kind() {
        SkillKind::Blow => !AbilityType::SWING.contains(&ability) && winds_up >= GREAT,
        _ => ability.strikes() && winds_up >= HEAVED,
    }
}

/// How long before its blow lands a heave begins: it opens on a little air,
/// and the throat catches on it this far in, a frame allowed for.
const OPENS: Duration = Duration::from_millis(60);

/// When an actor last let anything out, and the share of its health blows
/// have taken since it cried out at one.
#[derive(Default)]
pub struct Cried {
    last: Option<Duration>,
    sore: f32,
}

impl Cried {
    fn rested(&self, now: Duration) -> bool {
        self.last.is_none_or(|last| now - last >= REST)
    }
}

/// Has each fighter let out what this frame tells of it, once: the greatest
/// thing where there are several.
#[allow(clippy::too_many_arguments)]
pub fn cry(
    mut reader: MessageReader<Do>,
    fallen: Query<Entity, Added<DeathMarker>>,
    voiced: Query<(&Look, &Health)>,
    striking: Query<(Entity, &Activating), (With<Look>, With<Health>)>,
    tuning: Res<Tuning>,
    server: Res<Server>,
    time: Res<Time>,
    mut cried: Local<HashMap<Entity, Cried>>,
    mut voices: MessageWriter<Voiced>,
    mut plays: MessageWriter<Play>,
) {
    // What has healed is forgotten before this frame's blows are read, which
    // its health may have in it already
    cried.retain(|&ent, was| {
        let Ok((_, health)) = voiced.get(ent) else { return false };
        was.sore = was.sore.min(1.0 - health.state / health.max);
        true
    });
    let mut out: HashMap<Entity, Cry> = HashMap::new();
    for Do { event } in reader.read() {
        let (Event::Resolved { target: Some(target), damage, outcome: Outcome::Landed, dot: false, .. } | Event::Fell { ent: target, damage }) = *event else { continue };
        let Ok((_, health)) = voiced.get(target) else { continue };
        let was = cried.entry(target).or_default();
        was.sore += damage / health.max;
        if damage > 0.0 && was.sore >= SORE {
            out.insert(target, Cry::Hurt);
        }
    }
    out.extend(fallen.iter().map(|ent| (ent, Cry::Fall)));
    let now = time.elapsed();
    for (ent, cry) in out {
        let Ok((&look, _)) = voiced.get(ent) else { continue };
        let was = cried.entry(ent).or_default();
        if cry == Cry::Fall || was.rested(now) {
            *was = Cried { last: Some(now), sore: 0.0 };
            voices.write(Voiced::Cry { at: Some(ent), look, cry });
        }
    }
    let clock = server.now(now.as_millis());
    for (ent, activating) in &striking {
        let heaves = activating.0.is_some_and(|blow| heaved(blow.ability, &tuning) && blow.left(clock) <= OPENS);
        if !heaves {
            continue;
        }
        let was = cried.entry(ent).or_default();
        if was.rested(now) {
            was.last = Some(now);
            plays.write(Play::heave(ent));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::{components::activation::Activation, moment::Moment};

    const WHOLE: f32 = 100.0;

    struct Fight {
        app: App,
        fighters: [Entity; 3],
    }

    impl Fight {
        fn new() -> Self {
            let mut app = App::new();
            app.add_message::<Do>().add_message::<Voiced>().add_message::<Play>();
            app.init_resource::<Time>().init_resource::<Server>().insert_resource(Tuning::DEFAULT).add_systems(Update, cry);
            let fighters = std::array::from_fn(|_| app.world_mut().spawn((Look::default(), Health { state: WHOLE, max: WHOLE }, Activating::default())).id());
            Fight { app, fighters }
        }

        /// What is cried out, and by whom, at `events` told `after` the last.
        fn at(&mut self, after: Duration, events: &[Event]) -> Vec<(Entity, Cry)> {
            self.app.world_mut().resource_mut::<Time>().advance_by(after);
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

        /// How long before `ent`'s `ability` lands each heave is let out, as
        /// it winds the whole of it up.
        fn winds_up(&mut self, ent: Entity, ability: AbilityType) -> Vec<Duration> {
            const FRAME: Duration = Duration::from_millis(16);
            let now = |app: &App| app.world().resource::<Server>().now(app.world().resource::<Time>().elapsed().as_millis());
            let blow = Activation { ability, target: None, began: now(&self.app), length: Duration::from_secs_f32(Tuning::DEFAULT.activation(ability)) };
            self.app.world_mut().get_mut::<Activating>(ent).unwrap().0 = Some(blow);
            let mut heaves = Vec::new();
            while now(&self.app) < blow.ends() {
                assert!(self.at(FRAME, &[]).is_empty(), "it is no cry");
                let left = blow.left(now(&self.app));
                heaves.extend(self.app.world_mut().resource_mut::<Messages<Play>>().drain().map(|play| {
                    assert_eq!(play, Play::heave(ent));
                    left
                }));
            }
            self.app.world_mut().get_mut::<Activating>(ent).unwrap().0 = None;
            heaves
        }
    }

    /// `ability` of `ent`'s taking `share` of `target`'s health.
    fn lands(ent: Entity, ability: AbilityType, target: Entity, share: f32) -> Event {
        Event::Resolved { ent, ability, target: Some(target), damage: share * WHOLE, outcome: Outcome::Landed, dot: false, critical: false }
    }

    #[test]
    fn a_heavy_blow_is_heaved_once_just_before_it_lands() {
        let mut fight = Fight::new();
        let [striker, ..] = fight.fighters;
        for ability in AbilityType::ALL.into_iter().filter(|&ability| heaved(ability, &Tuning::DEFAULT)) {
            fight.at(REST, &[]);
            let heaves = fight.winds_up(striker, ability);
            assert!(matches!(heaves[..], [left] if left > Duration::ZERO && left <= OPENS), "{ability:?}: {heaves:?}");
        }
    }

    #[test]
    fn a_swing_and_a_quick_stab_are_silent() {
        let mut fight = Fight::new();
        let [striker, one, _] = fight.fighters;
        for blow in AbilityType::SWING.into_iter().chain([AbilityType::Backstab, AbilityType::Slash]) {
            assert!(fight.winds_up(striker, blow).is_empty(), "{blow:?}");
            assert!(fight.at(REST, &[lands(striker, blow, one, SORE / 10.0)]).is_empty(), "{blow:?}");
        }
    }

    #[test]
    fn a_blow_on_several_is_cried_out_by_each_it_hurts() {
        let mut fight = Fight::new();
        let [striker, one, other] = fight.fighters;
        let cries = fight.at(REST, &[one, other].map(|hit| lands(striker, AbilityType::Overpower, hit, SORE)));
        assert_eq!(cries, [(one, Cry::Hurt), (other, Cry::Hurt)]);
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
    fn one_rests_behind_a_heave_and_keeps_its_hurt_for_after() {
        let mut fight = Fight::new();
        let [striker, one, _] = fight.fighters;
        assert_eq!(fight.winds_up(one, AbilityType::Overpower).len(), 1);
        assert!(fight.winds_up(one, AbilityType::Overpower).is_empty());
        assert!(fight.at(REST / 2, &[lands(striker, AbilityType::Cut, one, SORE)]).is_empty());
        assert_eq!(fight.at(REST / 2, &[lands(striker, AbilityType::Cut, one, SORE / 10.0)]), [(one, Cry::Hurt)]);
    }

    #[test]
    fn the_blow_that_fells_one_is_cried_out_as_a_fall_whenever_it_comes() {
        let mut fight = Fight::new();
        let [striker, one, _] = fight.fighters;
        assert_eq!(fight.at(REST, &[lands(striker, AbilityType::Cut, one, SORE)]), [(one, Cry::Hurt)]);
        fight.app.world_mut().entity_mut(one).insert(DeathMarker { death_time: Moment::ZERO });
        assert_eq!(fight.at(REST / 10, &[lands(striker, AbilityType::Cut, one, SORE)]), [(one, Cry::Fall)]);
        assert!(fight.at(REST, &[]).is_empty(), "it falls once");
    }

    #[test]
    fn what_has_no_voice_and_what_is_no_blow_is_silent() {
        let mut fight = Fight::new();
        let [striker, one, _] = fight.fighters;
        let beast = fight.app.world_mut().spawn((Health { state: WHOLE, max: WHOLE }, Activating::default())).id();
        assert!(fight.winds_up(beast, AbilityType::Overpower).is_empty());
        assert_eq!(fight.at(REST, &[lands(beast, AbilityType::Overpower, one, SORE)]), [(one, Cry::Hurt)]);
        let tick = Event::Resolved { ent: striker, ability: AbilityType::Overpower, target: Some(one), damage: SORE * WHOLE, outcome: Outcome::Landed, dot: true, critical: false };
        assert!(fight.at(REST, &[tick]).is_empty(), "a wound's tick");
        for (ability, outcome) in [(AbilityType::Vigil, Outcome::Landed), (AbilityType::Overpower, Outcome::Interrupted), (AbilityType::Overpower, Outcome::Cancelled)] {
            assert!(fight.at(REST, &[Event::Resolved { ent: striker, ability, target: None, damage: 0.0, outcome, dot: false, critical: false }]).is_empty(), "{ability:?} {outcome:?}");
        }
    }
}
