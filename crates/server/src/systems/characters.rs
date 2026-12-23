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
    ActorAttributes,
};
use qrz::Qrz;

/// Whose character an actor in the world is.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(crate::systems::gathering::Hands)]
pub struct Character(pub Identity);

/// A character out of the world, as it left: how it looks, none where its
/// player has yet to choose, what it owns and wears, its
/// build and its bar, where it stood, where it stands at the hearth it
/// returns to, if it has one, and at the home it lives in, if it has one.
/// Its health is not kept, and it enters whole.
#[derive(Clone, Debug)]
pub struct Kept {
    pub look: Option<Look>,
    pub equipment: Equipment,
    pub inventory: Inventory,
    pub attrs: ActorAttributes,
    pub loadout: Loadout,
    pub at: Qrz,
    pub heading: Heading,
    pub home: Option<Qrz>,
    pub lives: Option<Qrz>,
}

impl Kept {
    /// A player's first character, standing at `at`: nothing worn, an
    /// empty bag, a whole build's steps to place and none placed, and the
    /// bar such a build carries. Unbuilt: levels are not earned, so a
    /// character is made holding every step.
    pub fn fresh(at: Qrz) -> Self {
        Self {
            look: None,
            equipment: Equipment::default(),
            inventory: Inventory::default(),
            attrs: ActorAttributes::default().at_level(ActorAttributes::STEPS),
            loadout: Loadout::default(),
            at,
            heading: Heading::default(),
            home: None,
            lives: None,
        }
    }
}

/// The players whose accounts are marked admins', each as it was when its
/// character was last recalled. It outlasts what [`Characters`] knows: an
/// admin who views an actor has left its character, which is then
/// forgotten.
#[derive(Resource, Default)]
pub struct Admins(HashSet<Identity>);

impl Admins {
    pub fn has(&self, identity: Identity) -> bool {
        self.0.contains(&identity)
    }

    /// Notes whether `identity`'s account is marked an admin's.
    pub fn mark(&mut self, identity: Identity, admin: bool) {
        if admin {
            self.0.insert(identity);
        } else {
            self.0.remove(&identity);
        }
    }
}

/// Every player's character out of the world.
#[derive(Resource, Default)]
pub struct Characters {
    /// Each player known: its character as it left, or none where it has
    /// yet to make one.
    known: HashMap<Identity, Option<Kept>>,
    wanted: Vec<Identity>,
    left: Vec<Identity>,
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

    /// What was kept of `identity` past the server: its character, or none
    /// where it has made none.
    pub fn recall(&mut self, identity: Identity, kept: Option<Kept>) {
        self.wanted.retain(|&wanted| wanted != identity);
        self.known.entry(identity).or_insert(kept);
    }

    /// `identity` is no longer this server's to know: it is asked after
    /// again before its character next enters.
    pub fn forget(&mut self, identity: Identity) {
        self.known.remove(&identity);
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
        characters.recall(WHO, None);
        assert!(characters.knows(WHO) && characters.as_left(WHO).is_none());
        let mut kept = Kept::fresh(Qrz { q: 3, r: -2, z: 5 });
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
        characters.set_look(WHO, Look::drawn(1), || Kept::fresh(at));
        assert!(characters.take_left().is_empty(), "no one's until it is recalled");
        characters.recall(WHO, None);
        characters.set_look(WHO, Look::drawn(1), || Kept::fresh(at));
        assert_eq!(characters.take_left(), vec![WHO], "kept past the server");
        let made = characters.as_left(WHO).expect("it was made").clone();
        assert_eq!((made.look, made.at), (Some(Look::drawn(1)), at));
        characters.set_look(WHO, Look::drawn(2), || panic!("it has a character"));
        let changed = characters.as_left(WHO).unwrap();
        assert_eq!((changed.look, changed.at), (Some(Look::drawn(2)), at));
    }

    #[test]
    fn a_character_waits_to_be_recalled() {
        let mut characters = Characters::default();
        assert!(!characters.knows(WHO));
        assert!(!characters.knows(WHO));
        assert_eq!(characters.take_wanted(), vec![WHO], "asked after once");
        characters.recall(WHO, None);
        assert!(characters.knows(WHO));
        assert!(characters.as_left(WHO).is_none(), "a new player makes its first");
        characters.forget(WHO);
        assert!(!characters.knows(WHO));
    }
}
