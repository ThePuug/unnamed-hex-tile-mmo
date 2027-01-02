//! What an admin asks be changed of a player's character, from the admin
//! console (`common::adjustment`). Each is made here, on the character in the
//! world, and nowhere else: whatever keeps the characters writes them as they
//! stand in the world, over anything it was told of them meanwhile. So one
//! asked of a player out of the world waits until that enters.

use std::collections::HashSet;

use bevy::prelude::*;
use common::{adjustment::Adjustment, network::Identity};
use common_bevy::{
    components::{resources::SpawnPoint, ActorAttributes, Experience},
    message::{Component, Do, Event, Try},
    tuning::Tuning,
};

use crate::systems::{characters::Character, equipment::Held};

/// An adjustment asked for, by its own number, and whose character is to have
/// it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Asked {
    pub id: i64,
    pub who: Identity,
    pub what: Adjustment,
}

/// The adjustments asked for and yet to be made.
#[derive(Resource, Debug, Default)]
pub struct Adjustments {
    asked: Vec<Asked>,
    /// Every one made, by its number: whatever keeps them may tell of one
    /// again that it has yet to hear was made.
    made: HashSet<i64>,
    /// Those made since the last [`Self::take_made`], and whose each was.
    unkept: Vec<(i64, Identity)>,
}

impl Adjustments {
    /// Every one that stands asked for, as whatever keeps them now says: one
    /// it no longer names was taken back.
    pub fn told(&mut self, asked: impl IntoIterator<Item = Asked>) {
        self.asked = asked.into_iter().filter(|asked| !self.made.contains(&asked.id)).collect();
    }

    /// What is asked of `who`, each to be made now.
    fn make(&mut self, who: Identity) -> Vec<Adjustment> {
        let (now, later): (Vec<Asked>, Vec<Asked>) = std::mem::take(&mut self.asked).into_iter().partition(|asked| asked.who == who);
        self.asked = later;
        self.made.extend(now.iter().map(|asked| asked.id));
        self.unkept.extend(now.iter().map(|asked| (asked.id, who)));
        now.into_iter().map(|asked| asked.what).collect()
    }

    /// Those made since the last call, each by its number and whose it was.
    pub fn take_made(&mut self) -> Vec<(i64, Identity)> {
        std::mem::take(&mut self.unkept)
    }
}

/// `attrs` at `level`: the same build where a character of that level holds as
/// many steps, and otherwise none of it placed.
fn at(attrs: &ActorAttributes, level: u32) -> ActorAttributes {
    let build = if ActorAttributes::fits(&attrs.pairs(), level) { *attrs } else { ActorAttributes::default() };
    build.at_level(level)
}

/// Makes what is asked of each character in the world, and tells everyone that
/// sees it. What its gear gives at its new level follows
/// (`equipment::gear_up`). One asked to be of the level it is keeps what it has
/// earned.
pub fn adjust(
    tuning: Res<Tuning>,
    haven: Option<Res<SpawnPoint>>,
    mut adjustments: ResMut<Adjustments>,
    mut tries: MessageWriter<Try>,
    mut writer: MessageWriter<Do>,
    mut players: Query<(Entity, &Character, Held, &mut Experience)>,
) {
    let Some(haven) = haven.filter(|_| !adjustments.asked.is_empty()) else { return };
    for (ent, &Character(who), mut held, mut experience) in &mut players {
        for what in adjustments.make(who) {
            info!("adjust: {ent} is asked to be {what:?}");
            match what {
                Adjustment::Level(level) if level != held.attrs.total_level() => {
                    *held.attrs = at(&held.attrs, level);
                    *experience = Experience::default();
                    writer.write(Do { event: Event::Incremental { ent, component: Component::Attributes(*held.attrs) } });
                    writer.write(Do { event: Event::Experience { ent, experience: *experience, earned: 0 } });
                    held.settle(&tuning, &mut writer);
                }
                Adjustment::Level(_) => {}
                Adjustment::Haven => {
                    tries.write(Try { event: Event::Teleport { ent, qrz: haven.0 } });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::{components::Attribute, moment::Moment, systems::combat::resources::Fighter};

    const WHO: Identity = Identity::Key([1; 16]);
    const OTHER: Identity = Identity::Key([2; 16]);

    fn world() -> App {
        let mut app = App::new();
        app.add_message::<Do>().add_message::<Try>().init_resource::<Tuning>().init_resource::<Adjustments>();
        app.insert_resource(SpawnPoint(qrz::Qrz { q: 3, r: 4, z: 5 }));
        app.add_systems(Update, adjust);
        app
    }

    fn enter(app: &mut App, who: Identity, attrs: ActorAttributes) -> Entity {
        app.world_mut().spawn((Character(who), Fighter::new(&Tuning::DEFAULT, attrs, Moment::ZERO), Experience(70))).id()
    }

    fn ask(app: &mut App, asked: &[(i64, Identity, Adjustment)]) {
        app.world_mut().resource_mut::<Adjustments>().told(asked.iter().map(|&(id, who, what)| Asked { id, who, what }));
        app.update();
    }

    fn stands(app: &App, ent: Entity) -> (u32, u32, u32) {
        let attrs = app.world().get::<ActorAttributes>(ent).unwrap();
        (attrs.total_level(), ActorAttributes::invested(&attrs.pairs()), app.world().get::<Experience>(ent).unwrap().0)
    }

    /// A higher level keeps the build, one too low to hold it clears it, and
    /// either begins with nothing earned. The level it has changes nothing.
    #[test]
    fn a_level_keeps_the_build_it_can_hold() {
        let mut app = world();
        let ent = enter(&mut app, WHO, ActorAttributes::in_one(Attribute::Power, 8));
        ask(&mut app, &[(1, WHO, Adjustment::Level(8))]);
        assert_eq!(stands(&app, ent), (8, 8, 70), "it is of that level");
        ask(&mut app, &[(2, WHO, Adjustment::Level(12))]);
        assert_eq!(stands(&app, ent), (12, 8, 0));
        ask(&mut app, &[(3, WHO, Adjustment::Level(8))]);
        assert_eq!(stands(&app, ent), (8, 8, 0), "it holds as many steps as it placed");
        ask(&mut app, &[(4, WHO, Adjustment::Level(5))]);
        assert_eq!(stands(&app, ent), (5, 0, 0));
        assert_eq!(app.world_mut().resource_mut::<Adjustments>().take_made(), [1, 2, 3, 4].map(|id| (id, WHO)));
    }

    /// One asked for is made once, though it is told of again, waits for its
    /// own player, and is made no more once taken back.
    #[test]
    fn what_is_asked_is_made_once_and_of_its_player_alone() {
        let mut app = world();
        let ent = enter(&mut app, WHO, ActorAttributes::in_one(Attribute::Power, 2));
        let asked = [(1, WHO, Adjustment::Level(9)), (2, OTHER, Adjustment::Level(20))];
        ask(&mut app, &asked);
        assert_eq!((stands(&app, ent).0, app.world_mut().resource_mut::<Adjustments>().take_made()), (9, vec![(1, WHO)]));
        // It rose since, and whatever keeps them has yet to hear
        app.world_mut().entity_mut(ent).insert(ActorAttributes::default().at_level(10));
        ask(&mut app, &asked);
        assert_eq!((stands(&app, ent).0, app.world_mut().resource_mut::<Adjustments>().take_made()), (10, vec![]));
        let other = enter(&mut app, OTHER, ActorAttributes::default().at_level(1));
        app.update();
        assert_eq!(stands(&app, other).0, 20, "made as it enters");
        ask(&mut app, &[(3, OTHER, Adjustment::Level(7))]);
        assert_eq!(stands(&app, other).0, 7);
        app.world_mut().despawn(other);
        ask(&mut app, &[(4, OTHER, Adjustment::Level(1))]);
        ask(&mut app, &[]);
        let back = enter(&mut app, OTHER, ActorAttributes::default().at_level(7));
        app.update();
        assert_eq!(stands(&app, back).0, 7, "taken back before it entered");
    }

    #[test]
    fn a_player_is_sent_to_the_haven_as_a_teleport_sends_it() {
        let mut app = world();
        let ent = enter(&mut app, WHO, ActorAttributes::default().at_level(1));
        ask(&mut app, &[(1, WHO, Adjustment::Haven)]);
        let sent: Vec<Try> = app.world_mut().resource_mut::<Messages<Try>>().drain().collect();
        assert!(matches!(sent[..], [Try { event: Event::Teleport { ent: who, qrz } }] if who == ent && (qrz.q, qrz.r) == (3, 4)), "{sent:?}");
    }
}
