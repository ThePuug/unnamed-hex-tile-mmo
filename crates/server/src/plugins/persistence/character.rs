//! A character as the store keeps it: JSON holding each item, stack and
//! skill by its number ([`stored`]).

use common::mount::Kind;
use common_bevy::components::{
    equipment::{Equipment, Inventory},
    heading::Heading,
    loadout::Loadout,
    look::Look,
    ActorAttributes, Experience, Mounts,
};
use common_bevy::tuning::Tuning;
use qrz::Qrz;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::stored;
use crate::systems::characters::Kept;

/// The admin console's Players page reads a character's level, experience,
/// build, pieces and place out of this by the names here.
#[derive(Serialize, Deserialize)]
struct State {
    /// How it looks; none where its player has yet to choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    look: Option<Value>,
    owned: Vec<Value>,
    worn: Vec<Value>,
    stock: Vec<Value>,
    attrs: ActorAttributes,
    /// Its experience toward its next level; none in a row kept before any was
    /// earned.
    #[serde(default)]
    experience: Experience,
    loadout: Value,
    /// Its second mount; none in a row kept before there was a choice.
    #[serde(default)]
    second: Option<u32>,
    /// The mounts it has unlocked, by number; none in a row kept before any
    /// were to be.
    #[serde(default)]
    mounts: Option<Vec<u32>>,
    at: Qrz,
    heading: Heading,
    /// Where it stands at the home it lives in; none where it lives in
    /// none. A row with no `returns` holds its hearth here.
    #[serde(default)]
    home: Option<Qrz>,
    /// Where it stands at the hearth it returns to; none where that is
    /// the haven.
    #[serde(default)]
    returns: Option<Qrz>,
}

/// What a character holds that this build cannot play, as the store kept
/// it. The character keeps it, out of the world, and is written with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dormant {
    owned: Vec<Value>,
    /// Those of `owned` it wears.
    worn: Vec<Value>,
    stock: Vec<Value>,
    /// A look naming what this build has not: what it is read as, and as
    /// kept. It stays kept until its player chooses another.
    look: Option<(Option<Look>, Value)>,
}

/// A character looking as `look`, standing at `at` facing `heading`, returning to `home`,
/// living at `lives` and holding `dormant` besides, as the store keeps it.
#[allow(clippy::too_many_arguments)]
pub fn state(look: Option<Look>, equipment: &Equipment, inventory: &Inventory, attrs: &ActorAttributes, experience: Experience, loadout: &Loadout, second: Kind, mounts: &Mounts, at: Qrz, heading: Heading, home: Option<Qrz>, lives: Option<Qrz>, dormant: &Dormant) -> String {
    let state = State {
        look: match &dormant.look {
            Some((read, kept)) if *read == look => Some(kept.clone()),
            _ => look.as_ref().map(stored::look),
        },
        owned: inventory.items.iter().copied().map(stored::item).chain(dormant.owned.iter().cloned()).collect(),
        worn: equipment.items().map(stored::item).chain(dormant.worn.iter().cloned()).collect(),
        stock: inventory.stock.iter().copied().map(stored::stack).chain(dormant.stock.iter().cloned()).collect(),
        // What it wears gives it that again as it enters
        attrs: attrs.geared(&Tuning::DEFAULT, None),
        experience,
        loadout: stored::loadout(loadout),
        second: Some(second.id()),
        mounts: Some(mounts.0.iter().map(|kind| kind.id()).collect()),
        at,
        heading,
        home: lives,
        returns: home,
    };
    serde_json::to_string(&state).expect("a character serializes")
}

/// `kept`, holding `dormant` besides, as the store keeps it.
pub fn kept(kept: &Kept, dormant: &Dormant) -> String {
    state(kept.look, &kept.equipment, &kept.inventory, &kept.attrs, kept.experience, &kept.loadout, kept.second, &kept.mounts, kept.at, kept.heading, kept.home, kept.lives, dormant)
}

/// The character `state` keeps, and what of it this build cannot play. It
/// wears only what it owns.
pub fn recalled(state: Value) -> Result<(Kept, Dormant), serde_json::Error> {
    let state: State = serde_json::from_value(state)?;
    let (items, owned) = stored::items(state.owned);
    let (stock, unstocked) = stored::stacks(state.stock);
    let mut equipment = Equipment::default();
    let (worn, unworn) = stored::items(state.worn);
    for item in worn.into_iter().filter(|item| items.contains(item)) {
        equipment.wear(item);
    }
    let look = state.look.as_ref().and_then(stored::read_look);
    let unlike = state.look.filter(|kept| look.as_ref().map(stored::look).as_ref() != Some(kept));
    let kept = Kept {
        look,
        equipment,
        inventory: Inventory { items, stock },
        attrs: state.attrs,
        experience: state.experience,
        loadout: stored::bar(&state.loadout),
        mounts: state.mounts.map_or_else(Mounts::default, |ids| Mounts(ids.into_iter().filter_map(Kind::of).collect())),
        second: state.second.and_then(Kind::of).filter(|kind| kind.is_second()).unwrap_or_default(),
        at: state.at,
        heading: state.heading,
        home: state.returns.or(state.home),
        lives: state.home,
    };
    Ok((kept, Dormant { owned, worn: unworn, stock: unstocked, look: unlike.map(|kept| (look, kept)) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::Stack;

    #[test]
    fn a_character_is_recalled_as_it_was_kept() {
        let mut was = Kept::fresh(Qrz { q: 9, r: -4, z: 2 }, 3);
        was.experience = Experience(1_250);
        was.inventory.add(Stack { kind: common::Stackable::Material(common::Material::Softwood), count: 5 });
        // It owns two pieces and wears one of them
        let piece = |seed| common_bevy::components::equipment::Item::of(common_bevy::components::equipment::Piece::named("sentinel-cuirass"), seed);
        was.inventory.items.extend([piece(0), piece(1)]);
        was.equipment.wear(piece(0));
        was.second = Kind::Skis;
        was.mounts.0.push(Kind::Skis);
        let text = kept(&was, &Dormant::default());
        let (back, dormant) = recalled(serde_json::from_str(&text).unwrap()).unwrap();
        assert_eq!(dormant, Dormant::default());
        assert_eq!(kept(&back, &dormant), text);
        assert_eq!((back.equipment, &back.inventory, back.at, back.second, &back.mounts), (was.equipment, &was.inventory, was.at, was.second, &was.mounts));
        assert_eq!((back.attrs.total_level(), back.experience), (3, was.experience));
        let mut before: Value = serde_json::from_str(&text).unwrap();
        for since in ["second", "mounts", "experience"] {
            before.as_object_mut().unwrap().remove(since);
        }
        let before = recalled(before).unwrap().0;
        assert_eq!((before.second, before.mounts, before.experience), (Kind::Glider, Mounts::default(), Experience::default()), "one kept before has what every character begins with");
    }

    /// What the admin console reads of a character stands where it looks.
    #[test]
    fn the_admin_console_finds_what_it_reads() {
        let mut was = Kept::fresh(Qrz { q: 9, r: -4, z: 2 }, 12);
        was.attrs = ActorAttributes::new(0, 2, 0, -5, 1, 0, 3, 0, 0).at_level(12);
        was.experience = Experience(70);
        let state: Value = serde_json::from_str(&kept(&was, &Dormant::default())).unwrap();
        let read = |path: &str| state.pointer(path).and_then(Value::as_i64);
        for (path, holds) in [
            ("/attrs/level", 12),
            ("/attrs/vitality_knowledge/spectrum", 2),
            ("/attrs/power_technique/axis", -5),
            ("/attrs/talent_resolve/axis", 3),
            ("/experience", 70),
            ("/at/q", 9),
            ("/at/r", -4),
        ] {
            assert_eq!(read(path), Some(holds), "{path}");
        }
        assert!(["worn", "owned"].iter().all(|list| state[list].is_array()));
    }

    /// A character kept before looks were is whole, with one to choose,
    /// and a look chosen comes back as it was.
    #[test]
    fn a_look_is_none_until_chosen_and_then_kept() {
        let was = Kept::fresh(Qrz { q: 9, r: -4, z: 2 }, 1);
        let text = kept(&was, &Dormant::default());
        assert!(!text.contains("look"), "as one kept before looks were");
        let (mut back, dormant) = recalled(serde_json::from_str(&text).unwrap()).unwrap();
        assert_eq!((back.look, back.at, &back.inventory), (None, was.at, &was.inventory));
        for seed in 0..50 {
            back.look = Some(Look::drawn(seed));
            let (again, dormant) = recalled(serde_json::from_str(&kept(&back, &dormant)).unwrap()).unwrap();
            assert_eq!(again.look, back.look);
            assert_eq!(dormant, Dormant::default());
        }
    }

    /// A look naming what this build has not is played as near as the
    /// build can and stays kept as it was, until its player chooses.
    #[test]
    fn a_look_of_another_build_is_kept_until_another_is_chosen() {
        let mut was = Kept::fresh(Qrz::default(), 1);
        was.look = Some(Look::drawn(3));
        let mut state: Value = serde_json::from_str(&kept(&was, &Dormant::default())).unwrap();
        state["look"]["face"] = serde_json::json!(250);
        let odd = state["look"].clone();
        let (mut back, dormant) = recalled(state).unwrap();
        assert_eq!(back.look.map(Look::fitted), back.look);
        let again: Value = serde_json::from_str(&kept(&back, &dormant)).unwrap();
        assert_eq!(again["look"], odd);
        back.look = Some(Look::drawn(4));
        let (chosen, _) = recalled(serde_json::from_str(&kept(&back, &dormant)).unwrap()).unwrap();
        assert_eq!(chosen.look, back.look);
    }

    /// What this build has no number for stays out of the world and in
    /// the store, and the rest of the character comes back.
    #[test]
    fn what_this_build_cannot_play_is_kept_and_written_back() {
        let was = Kept::fresh(Qrz::default(), 1);
        let mut state: Value = serde_json::from_str(&kept(&was, &Dormant::default())).unwrap();
        let gone = serde_json::json!({"piece": 4_000_000, "seed": 0});
        let coin = serde_json::json!({"coin": 1, "count": 30});
        state["owned"].as_array_mut().unwrap().push(gone.clone());
        state["worn"].as_array_mut().unwrap().push(gone.clone());
        state["stock"].as_array_mut().unwrap().push(coin.clone());
        let (back, dormant) = recalled(state).unwrap();
        assert_eq!(back.inventory.items, was.inventory.items);
        assert_eq!(back.equipment, was.equipment);
        let again: Value = serde_json::from_str(&kept(&back, &dormant)).unwrap();
        assert_eq!(again["owned"].as_array().unwrap().last(), Some(&gone));
        assert_eq!(again["worn"].as_array().unwrap().last(), Some(&gone), "still worn");
        assert_eq!(again["stock"].as_array().unwrap().last(), Some(&coin));
    }
}
