//! Items, stacks and skills as the store keeps them: each by the number
//! given it once, never by a name or a place in a table, which the next
//! build may change. What a build has no number for is not read as
//! anything: it comes back apart, as it was kept, for its holder to keep
//! on, so nothing kept is lost to a build that cannot play it.

use common::{network::Identity, Material, Stack, Stackable};
use common_bevy::{
    components::{
        equipment::{Item, Lot, Piece},
        loadout::Loadout,
        look::{Look, People, Trait},
    },
    gear::{Gives, Stat},
    message::AbilityType,
    systems::When,
};
use serde_json::{json, Value};

use crate::systems::haul::Owned;

/// An item, its level and what it gives where it gives anything, and its own
/// number where it is one of a kind.
pub fn item(item: Item) -> Value {
    let mut kept = json!({"piece": item.piece.id(), "seed": item.seed});
    if item.level > 0 {
        kept["level"] = json!(item.level);
    }
    if item.gives.quality() > 0 {
        kept["gives"] = item.gives.stats().map(Stat::id).collect();
    }
    if let Some(instance) = item.instance {
        kept["instance"] = json!(instance);
    }
    kept
}

/// A stackable kind, with no count.
pub fn kind(kind: Stackable) -> Value {
    match kind {
        Stackable::Material(material) => json!({"material": material.id()}),
    }
}

pub fn stack(stack: Stack) -> Value {
    let mut kept = kind(stack.kind);
    kept["count"] = json!(stack.count);
    kept
}

/// A stack and the player whose it is, by its provider's name for it;
/// a stack alone where it is no one's.
pub fn owned(owned: Owned) -> Value {
    let mut kept = stack(owned.stack);
    if let Some(who) = owned.who {
        kept["provider"] = json!(who.provider());
        kept["name"] = json!(who.name());
    }
    kept
}

/// What lies in a pile: a stack, or a piece.
pub fn lot(lot: Lot) -> Value {
    match lot {
        Lot::Stack(held) => stack(held),
        Lot::Piece(held) => item(held),
    }
}

/// What lies in a pile, and the calendar's moment it has lain there since.
pub fn lying(held: Lot, since: When) -> Value {
    let mut kept = lot(held);
    kept["since"] = json!(since.0);
    kept
}

/// The moment the pile `kept` says it has lain since; none for one kept
/// before any were said.
pub fn since(kept: &Value) -> Option<When> {
    kept.get("since")?.as_u64().map(When)
}

/// A bar, a skill's number to a key and nothing for an empty one.
pub fn loadout(loadout: &Loadout) -> Value {
    loadout.0.iter().map(|ability| ability.map(|ability| ability.id())).collect()
}

/// A look: its people, one of each thing the people may have, and how
/// far along each slider, and each trait of its voice, that is off its
/// middle, all by number.
pub fn look(look: &Look) -> Value {
    let slides: serde_json::Map<String, Value> = look
        .people
        .declared()
        .sliders
        .iter()
        .zip(look.slides)
        .filter(|(_, steps)| *steps != 0)
        .map(|(slider, steps)| (slider.id.to_string(), json!(steps)))
        .collect();
    let voice: serde_json::Map<String, Value> =
        Trait::ALL.iter().zip(look.voice).filter(|(_, steps)| *steps != 0).map(|(of, steps)| (of.id().to_string(), json!(steps))).collect();
    json!({
        "people": look.people.id(),
        "face": look.face,
        "build": look.build,
        "skin": look.skin,
        "iris": look.iris,
        "dye": look.dye,
        "ink": look.ink,
        "hair": look.hair.map(Piece::id),
        "beard": look.beard.map(Piece::id),
        "tail": look.tail.map(Piece::id),
        "marking": look.marking.map(Piece::id),
        "slides": slides,
        "voice": voice,
    })
}

/// The look `kept` holds, with what this build has in place of anything
/// it has not; none where it is of a people this build has not, or is no
/// look.
pub fn read_look(kept: &Value) -> Option<Look> {
    let people = People::kept_as(number(kept, "people")?)?;
    let one = |field| number(kept, field).and_then(|id| id.try_into().ok()).unwrap_or(0);
    let piece = |field| number(kept, field).and_then(Piece::kept_as);
    let mut look = Look {
        people,
        face: one("face"),
        build: one("build"),
        skin: one("skin"),
        iris: one("iris"),
        dye: one("dye"),
        ink: one("ink"),
        hair: piece("hair"),
        beard: piece("beard"),
        tail: piece("tail"),
        marking: piece("marking"),
        ..Look::plain(people)
    };
    let steps = |field: &str, id: u32| {
        let steps = kept.get(field).and_then(|steps| steps.get(id.to_string())).and_then(Value::as_i64);
        steps.unwrap_or(0).clamp(i8::MIN as i64, i8::MAX as i64) as i8
    };
    for (at, slider) in people.declared().sliders.iter().enumerate() {
        look.slides[at] = steps("slides", slider.id as u32);
    }
    look.voice = Trait::ALL.map(|of| steps("voice", of.id()));
    Some(look.fitted())
}

fn number(value: &Value, field: &str) -> Option<u32> {
    value.get(field)?.as_u64()?.try_into().ok()
}

fn read_item(kept: &Value) -> Option<Item> {
    let instance = match kept.get("instance") {
        Some(_) => Some(number(kept, "instance")?),
        None => None,
    };
    // A stat this build has not makes the piece one it cannot play, which is
    // kept as it is
    let gives = match kept.get("gives") {
        Some(gives) => gives.as_array()?.iter().map(|id| Stat::kept_as(id.as_u64()?.try_into().ok()?)).collect::<Option<Gives>>()?,
        None => Gives::NONE,
    };
    let level = number(kept, "level").unwrap_or(0).try_into().ok()?;
    Some(Item { piece: Piece::kept_as(number(kept, "piece")?)?, seed: number(kept, "seed")?.try_into().ok()?, level, gives, instance })
}

fn read_stack(kept: &Value) -> Option<Stack> {
    Some(Stack { kind: Stackable::Material(Material::kept_as(number(kept, "material")?)?), count: number(kept, "count")? })
}

/// `kept` as what this build reads of it, in order, and the rest as kept.
fn sorted<T>(kept: Vec<Value>, read: impl Fn(&Value) -> Option<T>) -> (Vec<T>, Vec<Value>) {
    let mut known = Vec::new();
    let mut unknown = Vec::new();
    for value in kept {
        match read(&value) {
            Some(read) => known.push(read),
            None => unknown.push(value),
        }
    }
    (known, unknown)
}

/// The items `kept` holds that this build has, and the rest as kept.
pub fn items(kept: Vec<Value>) -> (Vec<Item>, Vec<Value>) {
    sorted(kept, read_item)
}

/// What `kept` holds lying in a pile that this build has, each a stack
/// or a piece, and the rest as kept.
pub fn lots(kept: Vec<Value>) -> (Vec<Lot>, Vec<Value>) {
    sorted(kept, |value| read_stack(value).map(Lot::Stack).or_else(|| read_item(value).map(Lot::Piece)))
}

/// The stacks `kept` holds that this build has, each with the player
/// whose it is where it names one this build knows, and the rest as
/// kept. A stack naming a player of a provider this build does not know
/// is of the rest: read as no one's, it would be lost to its player.
pub fn owneds(kept: Vec<Value>) -> (Vec<Owned>, Vec<Value>) {
    sorted(kept, |value| {
        let who = match (value.get("provider"), value.get("name")) {
            (None, None) => None,
            (provider, name) => Some(Identity::named(provider?.as_str()?, name?.as_str()?)?),
        };
        Some(Owned { who, stack: read_stack(value)? })
    })
}

/// The stacks `kept` holds that this build has, and the rest as kept.
pub fn stacks(kept: Vec<Value>) -> (Vec<Stack>, Vec<Value>) {
    sorted(kept, read_stack)
}

/// The bar `kept` holds. A key whose skill the game no longer has, or
/// holds twice, is empty; anything that is no bar is a new character's.
pub fn bar(kept: &Value) -> Loadout {
    let Some(kept) = kept.as_array().filter(|kept| kept.len() == Loadout::DEFAULT.0.len()) else { return Loadout::DEFAULT };
    let mut bar = Loadout([None; 8]);
    for (key, kept) in kept.iter().enumerate() {
        let ability = kept.as_u64().and_then(|id| AbilityType::kept_as(id.try_into().ok()?));
        bar.0[key] = ability.filter(|ability| !bar.holds(*ability));
    }
    bar
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::{archetype::EnemyArchetype, plan::{What, Zone}};

    /// Two things under one number would each be kept as the other.
    #[test]
    fn every_number_is_one_things() {
        fn distinct(mut ids: Vec<u32>) -> bool {
            let count = ids.len();
            ids.sort();
            ids.dedup();
            ids.len() == count
        }
        assert!(distinct(Piece::all().map(Piece::id).collect()));
        assert!(distinct(Material::ALL.map(Material::id).to_vec()));
        assert!(distinct(AbilityType::ALL.map(AbilityType::id).to_vec()));
        assert!(distinct(EnemyArchetype::ALL.map(EnemyArchetype::id).to_vec()));
        assert!(distinct(Zone::ALL.map(Zone::id).to_vec()));
        assert!(distinct(What::ALL.map(What::id).to_vec()));
        assert!(distinct(Stat::ALL.map(Stat::id).to_vec()));
    }

    #[test]
    fn what_is_kept_reads_back_and_what_is_unknown_stays_as_kept() {
        let vest = Item::of(Piece::named("ranger-vest"), 5);
        let wood = Stack { kind: Stackable::Material(Material::Hardwood), count: 7 };
        let gone = json!({"piece": 4_000_000, "seed": 1});
        let odd = json!({"coin": 3, "count": 2});
        assert_eq!(items(vec![gone.clone(), item(vest)]), (vec![vest], vec![gone]));
        let one = Item { instance: Some(9), ..vest };
        assert_eq!(items(vec![item(one)]).0, vec![one], "one of a kind keeps its number");
        let fine = Item { level: 12, gives: [Stat::Force, Stat::Recovery].into_iter().collect(), ..vest };
        assert_eq!(items(vec![item(fine)]).0, vec![fine], "a piece keeps its level and what it gives");
        let mut newer = item(fine);
        newer["gives"] = json!([Stat::Force.id(), 4_000_000]);
        assert_eq!(items(vec![newer.clone()]), (vec![], vec![newer]), "nor is one that gives what this build has not read as giving less");
        assert_eq!((since(&lying(fine.into(), When(77))), since(&lot(fine.into()))), (Some(When(77)), None));
        assert_eq!(stacks(vec![stack(wood), odd.clone()]), (vec![wood], vec![odd.clone()]));
        assert_eq!(lots(vec![lot(one.into()), odd.clone(), lot(wood.into())]), (vec![one.into(), wood.into()], vec![odd]), "a pile holds either");
        let (mine, no_ones) = (Owned { who: Some(Identity::Key([4; 16])), stack: wood }, Owned { who: None, stack: wood });
        let strangers = json!({"material": Material::Hide.id(), "count": 1, "provider": "no such provider", "name": "ab"});
        assert_eq!(owneds(vec![owned(mine), stack(wood), strangers.clone()]), (vec![mine, no_ones], vec![strangers]), "a stack keeps whose it is");
    }

    #[test]
    fn a_bar_keeps_every_skill_the_game_still_has() {
        let mut was = Loadout::DEFAULT.placed(AbilityType::Kick, 2);
        assert_eq!(bar(&loadout(&was)), was);
        let mut kept = loadout(&was);
        kept[0] = json!(4_000_000);
        kept[1] = kept[2].clone();
        was.0[0] = None;
        was.0[1] = was.0[2];
        was.0[2] = None;
        assert_eq!(bar(&kept), was, "a key whose skill is gone, or held twice, is empty, and no other changes");
        assert!(bar(&kept).sound());
        assert_eq!(bar(&json!("no bar")), Loadout::DEFAULT);
    }
}
