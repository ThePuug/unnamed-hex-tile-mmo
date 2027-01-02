//! What an actor wears and what a player owns. The design is
//! `design/equipment.md` in the internal repo.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

pub use common::kit::Slot;
use common::kit::{self, Kind};

use super::look::Look;
use crate::{gear::Gives, settings::{Setting, Settings}};

/// A piece the asset build makes, cut for every body that can wear it:
/// one of `common::kit::PIECES`, by its place there. Which pieces there
/// are is the assets' to say; the game reads what each declares.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Piece(u8);

impl Piece {
    /// Every piece, in the order the assets declare them.
    pub fn all() -> impl Iterator<Item = Piece> {
        (0..kit::PIECES.len()).map(|at| Piece(at as u8))
    }

    /// The piece the assets call `name`. Panics where they declare none:
    /// a piece the code names is one the build must make.
    pub fn named(name: &str) -> Piece {
        Piece::called(name).unwrap_or_else(|| panic!("the assets declare no piece `{name}`"))
    }

    /// The piece the assets call `name`, or none where they declare none.
    pub fn called(name: &str) -> Option<Piece> {
        Piece::all().find(|piece| piece.name() == name)
    }

    fn declared(self) -> &'static kit::Piece {
        &kit::PIECES[self.0 as usize]
    }

    /// The number a store keeps the piece by: its own whatever the assets
    /// come to call it, where its place among them moves with every build.
    pub fn id(self) -> u32 {
        self.declared().id
    }

    /// The piece kept as `id`, or none where the assets no longer declare it.
    pub fn kept_as(id: u32) -> Option<Piece> {
        Piece::all().find(|piece| piece.id() == id)
    }

    /// The asset's name: the stem of `models/<name>-<actor>.glb`.
    pub fn name(self) -> &'static str {
        self.declared().name
    }

    /// The set the piece is of.
    pub fn set(self) -> &'static kit::Set {
        &kit::SETS[self.declared().set]
    }

    /// How many cuts it comes in, the common one the first
    /// ([`Item::shape`]).
    pub fn cuts(self) -> u8 {
        self.declared().shapes
    }

    /// The slot a piece is worn in.
    pub fn slot(self) -> Slot {
        self.slots()[0]
    }

    /// Every slot a piece fills, its own first: a cuirass whose skirt
    /// hangs where a girdle would fills the waist as well, and nothing is
    /// worn under it there.
    pub fn slots(self) -> &'static [Slot] {
        self.declared().fills
    }

    /// Whether the assets cut the piece for the body named `body`.
    pub fn fits(self, body: &str) -> bool {
        self.declared().wearers.contains(&body)
    }

    /// Whether it closes over the face it is worn on.
    pub fn shuts(self) -> bool {
        self.declared().shuts
    }

    /// The asset's name as a player reads it: `ranger-hood` is "Ranger Hood".
    pub fn display_name(self) -> String {
        self.name()
            .split('-')
            .map(|word| word[..1].to_uppercase() + &word[1..])
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// What the piece weighs, worn or carried: by its set's kind and the
    /// slot it goes in.
    pub fn weight(self) -> u32 {
        match (self.set().kind, self.slot()) {
            (Kind::Light, Slot::Torso) => 3,
            (Kind::Light, Slot::Legs | Slot::Feet) => 2,
            (Kind::Light, _) => 1,
            (Kind::Medium, Slot::Torso) => 6,
            (Kind::Medium, Slot::Legs) => 4,
            (Kind::Medium, Slot::Feet) => 3,
            (Kind::Medium, Slot::Waist) => 1,
            (Kind::Medium, _) => 2,
            (Kind::Heavy, Slot::Torso) => 10,
            (Kind::Heavy, Slot::Legs) => 6,
            (Kind::Heavy, Slot::Head | Slot::Feet) => 4,
            (Kind::Heavy, Slot::Waist) => 2,
            (Kind::Heavy, _) => 3,
            (Kind::Sword | Kind::Shield, _) => 3,
            (Kind::Axe | Kind::Mace, _) => 4,
            (Kind::Buckler, _) => 2,
            (Kind::Map, _) => 1,
            (Kind::Base | Kind::Hair | Kind::Beard | Kind::Tail | Kind::Marking, _) => 0,
        }
    }
}

/// The seed of a make in `cut` and `colouring`, each counting round at what a
/// seed can say of it. Every seed made is made by this.
pub fn make(cut: u8, colouring: u8) -> u8 {
    (cut & 0b11) << 6 | colouring & 0b111
}

/// One make of a piece: the piece, and the seed it is made in, a byte
/// ([`make`]): the cut in the high two bits ([`Item::shape`]), the first of
/// them the common one, and the set's colouring in the low three
/// ([`Item::colouring`]), so every cut comes in every colouring. Each reads
/// the same across a set, so the pieces of one seed match, and one past what
/// there is wraps, and is drawn as a further one once the assets have it.
/// The three bits between are for the skin a cut wears. Unbuilt: there is one
/// skin, and every seed has nought there, or what is owned would change its
/// look as more came.
/// What it gives whoever wears it is of a `level` and a few stats
/// (`crate::gear`); one giving none is plain.
/// Two items alike in all of it are the same thing, but for a piece each of
/// which is one of a kind: a map is `instance`, its own number, and
/// what it has charted is kept by that.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Item {
    pub piece: Piece,
    pub seed: u8,
    pub level: u8,
    pub gives: Gives,
    pub instance: Option<u32>,
}

impl Item {
    /// The make of `piece` in `seed`, plain, one like any other of it.
    pub fn of(piece: Piece, seed: u8) -> Item {
        Item { piece, seed, level: 0, gives: Gives::NONE, instance: None }
    }

    /// The number of the map this is, where it is one.
    pub fn map(self) -> Option<u32> {
        self.instance.filter(|_| self.piece.set().kind == Kind::Map)
    }

    /// Which of the piece's shapes it is cut in: a scene of its glTF.
    pub fn shape(self) -> usize {
        (self.seed >> 6) as usize % self.piece.cuts() as usize
    }

    /// What its cut is called, before its own name; none for the common one.
    pub fn prefix(self) -> Option<&'static str> {
        self.shape().checked_sub(1).map(|cut| self.piece.set().cuts[cut])
    }

    /// Which of its set's colourings it is made in.
    pub fn colouring(self) -> usize {
        (self.seed & 0b111) as usize % self.piece.set().colourings.len()
    }
}

/// What lies in one slot of a tile or fills one cell of a bag: a stack
/// of one kind, or one piece.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Lot {
    Stack(common::Stack),
    Piece(Item),
}

impl Lot {
    /// `cover` with this left lying in slot `k`: a stack as the pile of
    /// its material, a piece in a bundle.
    pub fn left(self, cover: common::Cover, k: usize) -> common::Cover {
        match self {
            Lot::Stack(common::Stack { kind: common::Stackable::Material(material), .. }) => common::gathering::left(cover, k, material),
            Lot::Piece(_) => common::gathering::bundled(cover, k),
        }
    }

    /// Adds `count` to the stack this is. A piece is one, and takes none.
    pub fn grow(&mut self, count: u32) {
        if let Lot::Stack(stack) = self {
            stack.count += count;
        }
    }

    /// Whether `other` lies on this as one pile: a stack of its kind. A
    /// piece is its own, and nothing joins it.
    pub fn joins(self, other: Lot) -> bool {
        matches!((self, other), (Lot::Stack(a), Lot::Stack(b)) if a.kind == b.kind)
    }
}

impl From<common::Stack> for Lot {
    fn from(stack: common::Stack) -> Lot {
        Lot::Stack(stack)
    }
}

impl From<Item> for Lot {
    fn from(item: Item) -> Lot {
        Lot::Piece(item)
    }
}

/// What an actor wears, one item to a slot, a piece that fills several
/// slots (`Piece::slots`) held in each. Server authority, sent to every
/// client that sees the actor.
#[derive(Clone, Component, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Equipment {
    worn: [Option<Item>; 8],
}

impl Equipment {
    pub fn worn(&self, slot: Slot) -> Option<Item> {
        self.worn[slot.index()]
    }

    pub fn is_worn(&self, item: Item) -> bool {
        self.worn(item.piece.slot()) == Some(item)
    }

    /// Wears `item` and returns what it took off: whatever held any slot
    /// it fills, each taken off whole.
    pub fn wear(&mut self, item: Item) -> Vec<Item> {
        let mut off = Vec::new();
        for &slot in item.piece.slots() {
            if let Some(held) = self.worn(slot) {
                if held != item && self.take_off(held) {
                    off.push(held);
                }
            }
        }
        for &slot in item.piece.slots() {
            self.worn[slot.index()] = Some(item);
        }
        off
    }

    /// Takes `item` off, out of every slot it fills; false when it was not
    /// worn.
    pub fn take_off(&mut self, item: Item) -> bool {
        let worn = self.is_worn(item);
        if worn {
            for &slot in item.piece.slots() {
                self.worn[slot.index()] = None;
            }
        }
        worn
    }

    /// Every item worn, once, however many slots it fills.
    pub fn items(&self) -> impl Iterator<Item = Item> + '_ {
        Slot::ALL.into_iter().filter_map(|slot| self.worn(slot).filter(|item| item.piece.slot() == slot))
    }

    /// Everything drawn on an actor of `look`: what it wears, and what is
    /// no item of anyone's, each piece of a base set (`Kind::Base`) none
    /// of whose slots anything is worn in, the look's hair where the head
    /// is bare, its beard but under a piece that closes over the face, and
    /// its tail and its marking always: one comes out through what is worn,
    /// and the other lies under it.
    pub fn shown(&self, look: Option<&Look>) -> impl Iterator<Item = Item> + '_ {
        let bare = |piece: &Piece| piece.slots().iter().all(|&slot| self.worn(slot).is_none());
        let hair = look.and_then(|look| look.hair).filter(bare);
        let beard = look.and_then(|look| look.beard).filter(|_| !self.worn(Slot::Head).is_some_and(|worn| worn.piece.shuts()));
        let base = Piece::all().filter(move |piece| piece.set().kind == Kind::Base && bare(piece));
        let always = look.map_or([None; 2], |look| [look.tail, look.marking]).into_iter().flatten();
        self.items().chain(base.chain(hair).chain(beard).chain(always).map(|piece| Item::of(piece, 0)))
    }
}

/// How many stacks the bag holds: a material stacks, one stack to a
/// material, and a piece is a stack of one.
pub const BAG_STACKS: usize = 27;

/// Everything a player owns, in the order it came by it: its pieces, worn
/// or not, and a stack of each stackable kind it carries. The bag is what
/// it owns and does not wear: wearing moves an item out of the bag and
/// never reorders this. Server authority, sent to its owner only.
#[derive(Clone, Component, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Inventory {
    pub items: Vec<Item>,
    pub stock: Vec<common::Stack>,
}

impl Inventory {
    pub fn contains(&self, item: Item) -> bool {
        self.items.contains(&item)
    }

    /// How many of `kind` the bag holds.
    pub fn count(&self, kind: common::Stackable) -> u32 {
        self.stock.iter().find(|s| s.kind == kind).map_or(0, |s| s.count)
    }

    /// Puts `stack` in the bag: onto the stack of its kind, or a new one
    /// after the rest.
    pub fn add(&mut self, stack: common::Stack) {
        match self.stock.iter_mut().find(|s| s.kind == stack.kind) {
            Some(held) => held.count += stack.count,
            None if stack.count > 0 => self.stock.push(stack),
            None => {}
        }
    }

    /// Takes up to `count` of `kind` out of the bag and returns what it
    /// took; a stack emptied frees its place, and the rest keep their order.
    pub fn remove(&mut self, kind: common::Stackable, count: u32) -> common::Stack {
        let Some(at) = self.stock.iter().position(|s| s.kind == kind) else { return common::Stack { kind, count: 0 } };
        let taken = count.min(self.stock[at].count);
        self.stock[at].count -= taken;
        if self.stock[at].count == 0 {
            self.stock.remove(at);
        }
        common::Stack { kind, count: taken }
    }

    /// The pieces in the bag: owned and not worn.
    pub fn bagged<'a>(&'a self, worn: &'a Equipment) -> impl Iterator<Item = Item> + 'a {
        self.items.iter().copied().filter(|&item| !worn.is_worn(item))
    }

    /// How many of the bag's [`BAG_STACKS`] its contents take.
    pub fn stacks(&self, worn: &Equipment) -> usize {
        self.bagged(worn).count() + self.stock.len()
    }

    /// What everything in the bag weighs. What is worn weighs nothing, or
    /// heavy armour would be paid for in what its wearer can carry home.
    pub fn weight(&self, worn: &Equipment) -> u32 {
        let pieces: u32 = self.bagged(worn).map(|i| i.piece.weight()).sum();
        let stock: u32 = self.stock.iter().map(|s| s.weight()).sum();
        pieces + stock
    }

    /// Whether the player carries past `Setting::BurdenLimit`.
    pub fn is_burdened(&self, worn: &Equipment, settings: &Settings) -> bool {
        self.weight(worn) > settings.get(Setting::BurdenLimit) as u32
    }

    /// How many of `kind` go in: as many as the weight left under
    /// `Setting::CarryLimit` carries, onto a stack of the kind already held
    /// or into a free one, and none of a new kind with no stack free. What
    /// weighs nothing goes in without end.
    pub fn room_for(&self, worn: &Equipment, kind: common::Stackable, settings: &Settings) -> u32 {
        if self.count(kind) == 0 && self.stacks(worn) >= BAG_STACKS {
            return 0;
        }
        (settings.get(Setting::CarryLimit) as u32).saturating_sub(self.weight(worn)).checked_div(kind.weight()).unwrap_or(u32::MAX)
    }

    /// Whether `piece` goes in: a stack free for it, and its weight
    /// under `Setting::CarryLimit`.
    pub fn takes(&self, worn: &Equipment, piece: Piece, settings: &Settings) -> bool {
        self.stacks(worn) < BAG_STACKS && self.weight(worn) + piece.weight() <= settings.get(Setting::CarryLimit) as u32
    }

    /// Has `better` in the place of `item`, which the player owns.
    pub fn replace(&mut self, item: Item, better: Item) {
        if let Some(held) = self.items.iter_mut().find(|held| **held == item) {
            *held = better;
        }
    }

    /// Takes `item` out of the bag; false where it is worn or not owned,
    /// and nothing is taken.
    pub fn take_out(&mut self, worn: &Equipment, item: Item) -> bool {
        let at = self.items.iter().position(|held| *held == item).filter(|_| !worn.is_worn(item));
        if let Some(at) = at {
            self.items.remove(at);
        }
        at.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, seed: u8) -> Item {
        Item::of(Piece::named(name), seed)
    }

    /// A player in the ranger's leather, owning what it wears and
    /// nothing else.
    fn dressed() -> (Equipment, Inventory) {
        let mut worn = Equipment::default();
        for name in ["ranger-hood", "ranger-vest", "ranger-gloves", "ranger-girdle", "ranger-pants", "ranger-boots"] {
            worn.wear(item(name, 2));
        }
        let bag = Inventory { items: worn.items().collect(), ..default() };
        (worn, bag)
    }

    fn of(material: common::Material, count: u32) -> common::Stack {
        common::Stack { kind: common::Stackable::Material(material), count }
    }

    #[test]
    fn wearing_displaces_what_held_the_slot() {
        let mut worn = Equipment::default();
        assert_eq!(worn.wear(item("ranger-pants", 0)), vec![]);
        assert_eq!(worn.wear(item("ranger-pants", 1)), vec![item("ranger-pants", 0)]);
        assert!(worn.is_worn(item("ranger-pants", 1)));
        assert!(!worn.is_worn(item("ranger-pants", 0)));
        assert_eq!(worn.items().count(), 1);
    }

    #[test]
    fn taking_off_only_what_is_worn() {
        let mut worn = Equipment::default();
        assert!(!worn.take_off(item("ranger-vest", 2)));
        worn.wear(item("ranger-vest", 2));
        assert!(!worn.take_off(item("ranger-vest", 0)));
        assert!(worn.take_off(item("ranger-vest", 2)));
        assert_eq!(worn.worn(Slot::Torso), None);
    }

    /// The cuirass fills the waist too: it takes the girdle off, and a
    /// girdle worn after takes the cuirass off, whole.
    #[test]
    fn the_cuirass_is_a_girdle_too() {
        let mut worn = Equipment::default();
        worn.wear(item("ranger-vest", 0));
        worn.wear(item("ranger-girdle", 0));
        let off = worn.wear(item("sentinel-cuirass", 0));
        assert_eq!(off, vec![item("ranger-vest", 0), item("ranger-girdle", 0)]);
        assert_eq!(worn.worn(Slot::Waist), Some(item("sentinel-cuirass", 0)));
        assert_eq!(worn.items().count(), 1);
        assert_eq!(worn.wear(item("ranger-girdle", 1)), vec![item("sentinel-cuirass", 0)]);
        assert_eq!(worn.worn(Slot::Torso), None);
        assert_eq!(worn.items().collect::<Vec<_>>(), vec![item("ranger-girdle", 1)]);
    }

    #[test]
    fn pants_and_boots_take_different_slots() {
        let mut worn = Equipment::default();
        worn.wear(item("ranger-pants", 0));
        worn.wear(item("ranger-boots", 0));
        assert_eq!(worn.items().count(), 2);
        assert_ne!(Piece::named("ranger-pants").slot(), Piece::named("ranger-boots").slot());
    }

    /// A body shows a base piece in the slot it fills until something
    /// is worn there, and never as one of the items it wears.
    #[test]
    fn a_base_piece_shows_where_nothing_is_worn() {
        let base = |worn: &Equipment| worn.shown(None).filter(|item| item.piece.set().kind == Kind::Base).collect::<Vec<_>>();
        let mut worn = Equipment::default();
        let bare = base(&worn);
        assert!(!bare.is_empty(), "the assets declare a base piece");
        assert_eq!(worn.items().count(), 0);
        for item in bare {
            let over = Piece::all().find(|piece| piece.set().kind.is_item() && piece.slot() == item.piece.slot()).unwrap();
            worn.wear(Item::of(over, 0));
            assert!(!base(&worn).contains(&item));
            assert!(worn.shown(None).any(|shown| shown.piece == over));
        }
    }

    /// Hair is drawn on a bare head alone, and a beard under any piece but
    /// one that closes over the face.
    #[test]
    fn hair_goes_under_a_hood_and_a_beard_under_a_shut_helm() {
        // Any piece stands in for either: which it is, is the look's to say
        let (hair, beard) = (Piece::named("ranger-hood"), Piece::named("acolyte-cap"));
        let look = Look { hair: Some(hair), beard: Some(beard), ..default() };
        let drawn = |worn: &Equipment, piece: Piece| worn.shown(Some(&look)).any(|item| item.piece == piece);
        assert!(drawn(&Equipment::default(), hair) && drawn(&Equipment::default(), beard));
        for piece in Piece::all().filter(|piece| piece.set().kind.is_item() && ![hair, beard].contains(piece)) {
            let mut worn = Equipment::default();
            worn.wear(Item::of(piece, 0));
            assert_eq!(drawn(&worn, hair), !piece.slots().contains(&Slot::Head), "{}", piece.name());
            assert_eq!(drawn(&worn, beard), !piece.shuts(), "{}", piece.name());
        }
    }

    /// What a player takes off goes into the bag, and what it wears
    /// leaves it.
    #[test]
    fn the_bag_is_what_is_owned_and_not_worn() {
        let (mut worn, mut bag) = dressed();
        assert_eq!(bag.items.len(), worn.items().count());
        assert_eq!(bag.stacks(&worn), 0);
        let vest = worn.worn(Slot::Torso).unwrap();
        worn.take_off(vest);
        assert_eq!(bag.bagged(&worn).collect::<Vec<_>>(), vec![vest]);
        bag.add(of(common::Material::Softwood, 4));
        assert_eq!(bag.stacks(&worn), 2);
        bag.add(of(common::Material::Softwood, 4));
        assert_eq!(bag.stacks(&worn), 2, "a material stacks");
        worn.wear(vest);
        assert_eq!(bag.stacks(&worn), 1);
    }

    /// What is worn weighs nothing, and what is bagged does; past the first
    /// limit a player is burdened, and nothing goes in past the second.
    #[test]
    fn weight_burdens_and_then_bars() {
        let settings = Settings::default();
        let carried = settings.get(Setting::CarryLimit) as u32;
        let (mut worn, mut bag) = dressed();
        assert_eq!(bag.weight(&worn), 0);
        let vest = worn.worn(Slot::Torso).unwrap();
        worn.take_off(vest);
        assert!(bag.weight(&worn) == vest.piece.weight() && !bag.is_burdened(&worn, &settings));
        let stone = common::Material::Basement;
        let kind = common::Stackable::Material(stone);
        while !bag.is_burdened(&worn, &settings) {
            assert!(bag.room_for(&worn, kind, &settings) > 0);
            bag.add(of(stone, 1));
        }
        assert!(bag.weight(&worn) > settings.get(Setting::BurdenLimit) as u32);
        bag.add(of(stone, bag.room_for(&worn, kind, &settings)));
        assert_eq!(bag.room_for(&worn, kind, &settings), 0);
        assert!(bag.weight(&worn) <= carried && bag.weight(&worn) + stone.weight() > carried);
    }

    /// A piece leaves the bag only while it is not worn, goes back in
    /// while there is a stack and the weight for it, and lies on the
    /// ground as its own pile, which nothing joins.
    #[test]
    fn a_piece_is_dropped_from_the_bag_and_lies_alone() {
        let settings = Settings::default();
        let (mut worn, mut bag) = dressed();
        let vest = worn.worn(Slot::Torso).unwrap();
        assert!(!bag.take_out(&worn, vest), "what is worn stays on");
        worn.take_off(vest);
        assert!(bag.take_out(&worn, vest));
        assert!(!bag.contains(vest) && !bag.take_out(&worn, vest));
        assert!(bag.takes(&worn, vest.piece, &settings));
        bag.add(of(common::Material::Fibre, bag.room_for(&worn, common::Stackable::Material(common::Material::Fibre), &settings)));
        assert!(!bag.takes(&worn, vest.piece, &settings), "no weight left for it");

        let (wood, lying) = (Lot::from(of(common::Material::Softwood, 2)), Lot::from(vest));
        assert!(wood.joins(of(common::Material::Softwood, 5).into()));
        assert!(!wood.joins(of(common::Material::Hardwood, 5).into()));
        assert!(!lying.joins(lying) && !lying.joins(wood) && !wood.joins(lying));
        let bare = common::Cover::NONE;
        assert_eq!(lying.left(bare, 3).content(3), common::Content::Bundle);
        assert_eq!(wood.left(bare, 3).content(3), common::Content::Pile(common::Material::Softwood));
    }

    /// Taking out never takes more than the bag holds; a stack emptied
    /// frees its place and leaves the others in order.
    #[test]
    fn taking_out_frees_an_emptied_stack() {
        let mut bag = Inventory::default();
        bag.add(of(common::Material::Softwood, 4));
        bag.add(of(common::Material::Limestone, 3));
        bag.add(of(common::Material::Hardwood, 2));
        let limestone = common::Stackable::Material(common::Material::Limestone);
        assert_eq!(bag.remove(limestone, 1).count, 1);
        assert_eq!(bag.count(limestone), 2);
        assert_eq!(bag.remove(limestone, 9).count, 2, "no more than the bag holds");
        assert_eq!(bag.stock, vec![of(common::Material::Softwood, 4), of(common::Material::Hardwood, 2)]);
        assert_eq!(bag.remove(limestone, 1).count, 0);
    }

    /// A new material needs a free stack; one already carried does not.
    #[test]
    fn a_full_bag_takes_only_what_it_stacks() {
        let settings = Settings::default();
        let worn = Equipment::default();
        let mut bag = Inventory::default();
        let pieces: Vec<Item> = Piece::all().flat_map(|piece| (0..piece.set().colourings.len() as u8).map(move |colouring| Item::of(piece, make(0, colouring)))).collect();
        bag.items = pieces.into_iter().cycle().take(BAG_STACKS - 1).collect();
        bag.add(of(common::Material::Softwood, 1));
        assert_eq!(bag.stacks(&worn), BAG_STACKS);
        assert!(bag.room_for(&worn, common::Stackable::Material(common::Material::Softwood), &settings) > 0);
        assert_eq!(bag.room_for(&worn, common::Stackable::Material(common::Material::Hardwood), &settings), 0);
    }

    /// Any seed is a cut its piece has in a colouring its set has, and
    /// between them the seeds are every cut in every colouring.
    #[test]
    fn the_seeds_are_every_cut_in_every_colouring() {
        for piece in Piece::all() {
            let (cuts, colourings) = (piece.declared().shapes as usize, piece.set().colourings.len());
            let makes: std::collections::HashSet<_> = (0..=u8::MAX).map(|seed| Item::of(piece, seed)).map(|item| (item.shape(), item.colouring())).collect();
            assert!(makes.iter().all(|&(cut, colouring)| cut < cuts && colouring < colourings), "{}", piece.name());
            assert_eq!(makes.len(), cuts * colourings, "{}", piece.name());
        }
    }

    /// What a make is asked for in is what its seed says, and no seed made says a
    /// skin, whatever it is asked for.
    #[test]
    fn a_make_says_its_cut_and_its_colouring_and_no_skin() {
        let vest = Piece::named("ranger-vest");
        for (cut, colouring) in (0..vest.cuts()).flat_map(|cut| (0..8).map(move |colouring| (cut, colouring))) {
            let item = Item::of(vest, make(cut, colouring));
            assert_eq!((item.shape(), item.colouring()), (cut as usize, colouring as usize));
        }
        assert!((0..=u8::MAX).all(|any| make(any, any) & 0b0011_1000 == 0));
    }

}
