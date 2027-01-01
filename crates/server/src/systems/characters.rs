//! The characters the server knows: each player's, in the world or as it
//! left it. A character that leaves is kept here and enters again as it
//! left. How they are kept past the server is not this module's to know:
//! it asks after a player it does not know, and whatever keeps them
//! recalls it, and forgets it here once it is kept as it left.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use common::network::Identity;
use common_bevy::components::{
    equipment::{Equipment, Inventory},
    heading::Heading,
    loadout::Loadout,
    look::Look,
    name::CharacterName,
    ActorAttributes, Experience,
};
use qrz::Qrz;

/// Whose character an actor in the world is.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(crate::systems::gathering::Hands)]
pub struct Character(pub Identity);

/// A character out of the world, as it left: how it looks, none where its
/// player has yet to choose, what it owns and wears, its
/// level and its experience toward the next, its build and its bar, where it
/// stood, where it stands at the hearth it returns to, if it has one, and at
/// the home it lives in, if it has one.
/// Its health is not kept, and it enters whole.
#[derive(Clone, Debug)]
pub struct Kept {
    pub look: Option<Look>,
    pub equipment: Equipment,
    pub inventory: Inventory,
    pub attrs: ActorAttributes,
    pub experience: Experience,
    pub loadout: Loadout,
    pub second: common::mount::Kind,
    pub mounts: common_bevy::components::Mounts,
    pub at: Qrz,
    pub heading: Heading,
    pub home: Option<Qrz>,
    pub lives: Option<Qrz>,
}

impl Kept {
    /// A player's first character, of `level`, standing at `at`: nothing worn,
    /// an empty bag, a step to place for each level and none placed, and the bar
    /// any build carries.
    pub fn fresh(at: Qrz, level: u32) -> Self {
        Self {
            look: None,
            equipment: Equipment::default(),
            inventory: Inventory::default(),
            attrs: ActorAttributes::default().at_level(level),
            experience: Experience::default(),
            loadout: Loadout::default(),
            second: common::mount::Kind::default(),
            mounts: common_bevy::components::Mounts::default(),
            at,
            heading: Heading::default(),
            home: None,
            lives: None,
        }
    }
}

/// The players whose accounts are marked admins', every one, in the world
/// or not, as whatever keeps the marks last said.
#[derive(Resource, Debug, Default, PartialEq)]
pub struct Admins(HashSet<Identity>);

impl Admins {
    pub fn has(&self, identity: Identity) -> bool {
        self.0.contains(&identity)
    }

    pub fn count(&self) -> usize {
        self.0.len()
    }
}

impl FromIterator<Identity> for Admins {
    fn from_iter<T: IntoIterator<Item = Identity>>(players: T) -> Self {
        Self(players.into_iter().collect())
    }
}

/// Every player's character out of the world.
#[derive(Resource, Default)]
pub struct Characters {
    /// Each player known: its character as it left, or none where it has
    /// yet to make one.
    known: HashMap<Identity, Option<Kept>>,
    /// What the character of each player known is called, where it has a
    /// name.
    names: HashMap<Identity, CharacterName>,
    /// The names players ask for, each as far as it has come.
    naming: HashMap<Identity, Naming>,
    wanted: Vec<Identity>,
    left: Vec<Identity>,
}

/// How far a name asked for has come.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Naming {
    /// Whatever keeps the names has yet to be asked.
    Wanted(CharacterName),
    Asked,
    /// It is another character's.
    Taken,
}

impl Characters {
    /// Whether `identity`'s character may enter: whether it has been
    /// [`Self::recall`]ed. Where it has not, it is asked after, once.
    pub fn knows(&mut self, identity: Identity) -> bool {
        if self.known.contains_key(&identity) {
            return true;
        }
        if !self.wanted.contains(&identity) {
            self.wanted.push(identity);
        }
        false
    }

    /// `identity`'s character as it left the world, or none where it has
    /// made none.
    pub fn as_left(&self, identity: Identity) -> Option<&Kept> {
        self.known.get(&identity)?.as_ref()
    }

    /// `identity`'s character left the world as `kept`. Nothing is kept of
    /// one that is no longer this server's to know ([`Self::forget`]).
    pub fn leave(&mut self, identity: Identity, kept: Kept) {
        let Some(known) = self.known.get_mut(&identity) else { return };
        *known = Some(kept);
        self.left.push(identity);
    }

    /// `identity`'s character, out of the world, looks as `look` from
    /// here on, and one is made by `fresh` where it has none yet. It is
    /// kept as one that has left is. Nothing comes of it for a player not
    /// known here.
    pub fn set_look(&mut self, identity: Identity, look: Look, fresh: impl FnOnce() -> Kept) {
        let Some(known) = self.known.get_mut(&identity) else { return };
        known.get_or_insert_with(fresh).look = Some(look);
        self.left.push(identity);
    }

    /// What `identity`'s character is called, or none where it has no
    /// name.
    pub fn name(&self, identity: Identity) -> Option<CharacterName> {
        self.names.get(&identity).copied()
    }

    /// Asks that `identity`'s character be called `name`, for good. None
    /// while whatever keeps the names has yet to say: asked again until
    /// then, it says whether the character is called that now, or the name
    /// is another's.
    pub fn call(&mut self, identity: Identity, name: CharacterName) -> Option<bool> {
        if self.names.contains_key(&identity) {
            return Some(true);
        }
        match self.naming.get(&identity) {
            Some(Naming::Taken) => {
                self.naming.remove(&identity);
                Some(false)
            }
            Some(_) => None,
            None => {
                self.naming.insert(identity, Naming::Wanted(name));
                None
            }
        }
    }

    /// The names asked for since the last call, and by whom.
    pub fn take_names_wanted(&mut self) -> Vec<(Identity, CharacterName)> {
        self.naming.iter_mut().filter_map(|(&identity, naming)| {
            let Naming::Wanted(name) = *naming else { return None };
            *naming = Naming::Asked;
            Some((identity, name))
        }).collect()
    }

    /// Whether `identity`'s character is called `name` from here on, or
    /// the name is another's.
    pub fn called(&mut self, identity: Identity, name: CharacterName, granted: bool) {
        // Forgotten meanwhile, it is told of its name as it is recalled
        if !self.known.contains_key(&identity) {
            return;
        }
        if granted {
            self.naming.remove(&identity);
            self.names.insert(identity, name);
        } else {
            self.naming.insert(identity, Naming::Taken);
        }
    }

    /// What was kept of `identity` past the server: its character, or none
    /// where it has made none, and what that is called.
    pub fn recall(&mut self, identity: Identity, name: Option<CharacterName>, kept: Option<Kept>) {
        self.wanted.retain(|&wanted| wanted != identity);
        self.known.entry(identity).or_insert(kept);
        if let Some(name) = name {
            self.names.insert(identity, name);
        }
    }

    /// `identity` is no longer this server's to know: it is asked after
    /// again before its character next enters.
    pub fn forget(&mut self, identity: Identity) {
        self.known.remove(&identity);
        self.names.remove(&identity);
        self.naming.remove(&identity);
    }

    /// The players asked after since the last call.
    pub fn take_wanted(&mut self) -> Vec<Identity> {
        std::mem::take(&mut self.wanted)
    }

    /// The players whose characters left the world since the last call.
    pub fn take_left(&mut self) -> Vec<Identity> {
        std::mem::take(&mut self.left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHO: Identity = Identity::Key([7; 16]);

    #[test]
    fn a_character_enters_as_it_left() {
        let mut characters = Characters::default();
        characters.recall(WHO, None, None);
        assert!(characters.knows(WHO) && characters.as_left(WHO).is_none());
        let mut kept = Kept::fresh(Qrz { q: 3, r: -2, z: 5 }, 1);
        kept.inventory.add(common::Stack { kind: common::Stackable::Material(common::Material::Softwood), count: 4 });
        characters.leave(WHO, kept.clone());
        let back = characters.as_left(WHO).expect("it left");
        assert_eq!((back.at, &back.inventory), (kept.at, &kept.inventory));
        assert_eq!(characters.take_left(), vec![WHO]);
        // Another server's now, it leaves nothing here
        characters.forget(WHO);
        characters.leave(WHO, kept);
        assert!(!characters.knows(WHO) && characters.take_left().is_empty());
    }

    /// A look makes a new player's character and changes one there is, of
    /// which nothing else is touched.
    #[test]
    fn a_look_is_set_on_the_character_there_is() {
        let mut characters = Characters::default();
        let at = Qrz { q: 3, r: -2, z: 5 };
        characters.set_look(WHO, Look::drawn(1), || Kept::fresh(at, 1));
        assert!(characters.take_left().is_empty(), "no one's until it is recalled");
        characters.recall(WHO, None, None);
        characters.set_look(WHO, Look::drawn(1), || Kept::fresh(at, 1));
        assert_eq!(characters.take_left(), vec![WHO], "kept past the server");
        let made = characters.as_left(WHO).expect("it was made").clone();
        assert_eq!((made.look, made.at), (Some(Look::drawn(1)), at));
        characters.set_look(WHO, Look::drawn(2), || panic!("it has a character"));
        let changed = characters.as_left(WHO).unwrap();
        assert_eq!((changed.look, changed.at), (Some(Look::drawn(2)), at));
    }

    /// A name is one character's, for good, once whatever keeps them says
    /// so, and one that is another's may be followed by a second choice.
    #[test]
    fn a_name_is_asked_for_and_then_kept() {
        let name = |typed| CharacterName::new(typed).unwrap();
        let mut characters = Characters::default();
        characters.recall(WHO, None, None);
        assert_eq!(characters.call(WHO, name("Reed")), None);
        assert_eq!(characters.take_names_wanted(), vec![(WHO, name("Reed"))]);
        assert_eq!((characters.call(WHO, name("Reed")), characters.take_names_wanted()), (None, vec![]), "asked once");
        characters.called(WHO, name("Reed"), false);
        assert_eq!((characters.call(WHO, name("Reed")), characters.name(WHO)), (Some(false), None));
        assert_eq!(characters.call(WHO, name("Rush")), None, "another may be asked for");
        characters.take_names_wanted();
        characters.called(WHO, name("Rush"), true);
        assert_eq!((characters.call(WHO, name("Other")), characters.name(WHO)), (Some(true), Some(name("Rush"))), "it has its name");
        characters.forget(WHO);
        assert_eq!(characters.name(WHO), None);
        characters.recall(WHO, Some(name("Rush")), None);
        assert_eq!(characters.name(WHO), Some(name("Rush")));
    }

    #[test]
    fn a_character_waits_to_be_recalled() {
        let mut characters = Characters::default();
        assert!(!characters.knows(WHO));
        assert!(!characters.knows(WHO));
        assert_eq!(characters.take_wanted(), vec![WHO], "asked after once");
        characters.recall(WHO, None, None);
        assert!(characters.knows(WHO));
        assert!(characters.as_left(WHO).is_none(), "a new player makes its first");
        characters.forget(WHO);
        assert!(!characters.knows(WHO));
    }
}
