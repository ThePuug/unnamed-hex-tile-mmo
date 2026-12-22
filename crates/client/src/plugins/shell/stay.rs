//! State that lasts a stay in the world: declared so where it is made, and
//! made anew as the stay ends, so the next one starts from nothing.

use bevy::prelude::*;

use super::{leave_world, InWorld};

/// The local player's character is gone from the client: out of the world,
/// or out of it for the client to see as another actor.
#[derive(Event)]
pub struct Parted;

pub trait Stays {
    /// Keeps what `fresh` makes for as long as the client is in a world:
    /// made as the app starts, and again as it leaves one.
    fn of_the_world<T: Resource>(&mut self, fresh: fn() -> T) -> &mut Self;

    /// Keeps what `fresh` makes for as long as the local player has the one
    /// character: made as the app starts, and again as that one is gone
    /// ([`Parted`]).
    fn of_the_character<T: Resource>(&mut self, fresh: fn() -> T) -> &mut Self;
}

impl Stays for App {
    fn of_the_world<T: Resource>(&mut self, fresh: fn() -> T) -> &mut Self {
        self.insert_resource(fresh());
        // What takes the world down reads what the world was
        self.add_systems(OnExit(InWorld), (move |mut commands: Commands| commands.insert_resource(fresh())).after(leave_world))
    }

    fn of_the_character<T: Resource>(&mut self, fresh: fn() -> T) -> &mut Self {
        self.insert_resource(fresh());
        self.add_observer(move |_: On<Parted>, mut commands: Commands| commands.insert_resource(fresh()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::shell::Stage;

    #[derive(Resource, Default)]
    struct Ground(u32);
    #[derive(Resource, Default)]
    struct Panel(u32);

    /// A stay ends and both are made anew; the character gone and the world
    /// still there, its own alone.
    #[test]
    fn a_stay_starts_from_nothing() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin);
        app.init_state::<Stage>();
        app.add_computed_state::<InWorld>();
        app.of_the_world(Ground::default).of_the_character(Panel::default);
        app.add_systems(OnExit(InWorld), |mut commands: Commands| commands.trigger(Parted));
        let to = |app: &mut App, stage: Stage| {
            app.world_mut().resource_mut::<NextState<Stage>>().set(stage);
            app.update();
        };
        let mark = |app: &mut App| {
            app.world_mut().resource_mut::<Ground>().0 = 1;
            app.world_mut().resource_mut::<Panel>().0 = 1;
        };
        let held = |app: &App| (app.world().resource::<Ground>().0, app.world().resource::<Panel>().0);
        to(&mut app, Stage::Loading);
        mark(&mut app);
        to(&mut app, Stage::Playing);
        assert_eq!(held(&app), (1, 1), "loaded, the stay goes on");
        app.world_mut().trigger(Parted);
        app.world_mut().flush();
        assert_eq!(held(&app), (1, 0), "seeing as another, the world is the same");
        mark(&mut app);
        to(&mut app, Stage::CharacterSelect);
        assert_eq!(held(&app), (0, 0));
    }
}
