//! The attributes tab's respec: a draft of the three pairs, changed from the
//! numpad one pair at a time a step at a time, and sent to the server out of
//! combat when every step the character holds is in.

use bevy::prelude::*;

use crate::{
    systems::{
        character_panel::*,
        focus::Panel,
    },
};
use common_bevy::{
    components::{Actor, ActorAttributes, Pair},
    message::{Do, Event as GameEvent, Try},
};

/// One step of a pair, made by one key.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    Axis(i8),
    Spectrum(i8),
    Shift(i8),
}

/// The keys that change the pair under the cursor, set out as a pair is
/// drawn: spectrum over its bar, axis at its ends, shift along it.
const KEYS: [(KeyCode, Change, &str); 6] = [
    (KeyCode::Numpad7, Change::Spectrum(-1), "Narrow the pair's spectrum"),
    (KeyCode::Numpad9, Change::Spectrum(1), "Widen the pair's spectrum"),
    (KeyCode::Numpad4, Change::Axis(-1), "Move the pair's axis left"),
    (KeyCode::Numpad6, Change::Axis(1), "Move the pair's axis right"),
    (KeyCode::Numpad1, Change::Shift(-1), "Shift the pair left"),
    (KeyCode::Numpad3, Change::Shift(1), "Shift the pair right"),
];

/// The keys that act on the panel as a whole.
const KEYCODE_NEXT_PAIR: KeyCode = KeyCode::NumpadDecimal;
const KEYCODE_APPLY: KeyCode = KeyCode::NumpadEnter;

/// `draft` with `change` made to its pair `at`: the shift is kept to what the
/// pair allows, and a change that puts in more steps than a character of
/// `level` holds is refused, leaving the draft as it was.
pub fn step(mut draft: [Pair; 3], at: usize, change: Change, level: u32) -> [Pair; 3] {
    let before = draft;
    let pair = &mut draft[at];
    let mut shift = pair.shift;
    match change {
        Change::Axis(by) => pair.axis = pair.axis.saturating_add(by),
        Change::Spectrum(by) => pair.spectrum = pair.spectrum.saturating_add(by).max(0),
        Change::Shift(by) => shift = shift.saturating_add(by),
    }
    pair.set_shift(shift);
    if ActorAttributes::fits(&draft, level) { draft } else { before }
}

/// On the attributes tab: `.` moves the cursor to the next
/// pair, wrapping to the first; the keys of [`KEYS`] change the pair under it
/// in the draft; Enter sends the draft once it has put in every step, out of
/// combat.
pub fn handle_numpad(
    mut keys: crate::systems::help::Keys,
    mut state: ResMut<CharacterPanelState>,
    player: Query<(Entity, &ActorAttributes, Option<&common_bevy::components::resources::CombatState>), With<Actor>>,
    mut writer: MessageWriter<Try>,
) {
    if state.tab != PanelTab::Attributes {
        return;
    }
    let Ok((ent, attrs, combat)) = player.single() else { return };
    let level = attrs.total_level();
    let mut keys = keys.of(Panel::Character);
    if keys.pressed(KEYCODE_NEXT_PAIR, "Move to the next pair") {
        state.pair = (state.pair + 1) % 3;
    }
    for (key, change, does) in KEYS {
        if keys.pressed(key, does) {
            let own = attrs.pairs();
            let draft = step(state.pending_respec.unwrap_or(own), state.pair, change, level);
            state.pending_respec = (draft != own).then_some(draft);
        }
    }
    if keys.pressed(KEYCODE_APPLY, "Apply the respec once every step is put in, out of combat") {
        let fighting = combat.is_some_and(|combat| combat.in_combat);
        if let Some(draft) = state.pending_respec.filter(|draft| !fighting && ActorAttributes::is_complete(draft, level)) {
            // The draft stays until the server confirms it.
            writer.write(Try { event: GameEvent::RespecAttributes { ent, pairs: draft } });
        }
    }
}

/// Puts the build the server says an actor holds now on that actor,
/// whoever it is. The client's own character's ends the draft in hand.
pub fn handle_respec_confirmed(
    mut state: ResMut<CharacterPanelState>,
    mut reader: MessageReader<Do>,
    mut actors: Query<(&mut ActorAttributes, Has<Actor>)>,
) {
    for message in reader.read() {
        let GameEvent::RespecAttributes { ent, pairs } = &message.event else { continue };
        let Ok((mut attrs, own)) = actors.get_mut(*ent) else { continue };
        attrs.apply_respec(*pairs);
        if own {
            state.pending_respec = None;
        }
    }
}

/// Shows the apply label while a respec is in hand, and while the character holds
/// a step it has yet to put in.
pub fn toggle_apply_label(
    state: Res<CharacterPanelState>,
    player: Query<&ActorAttributes, With<Actor>>,
    mut label_query: Query<&mut Visibility, With<ApplyRespecLabel>>,
) {
    let Ok(mut vis) = label_query.single_mut() else {
        return;
    };

    let left = player.single().is_ok_and(|attrs| ActorAttributes::unplaced(&attrs.pairs(), attrs.total_level()) > 0);
    vis.set_if_neq(if left || state.has_pending_changes() { Visibility::Inherited } else { Visibility::Hidden });
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEVEL: u32 = 6;
    /// One that holds a whole build, with no step placed
    const NEW: u32 = ActorAttributes::STEPS;
    const CHANGES: [Change; 6] = [
        Change::Axis(-1),
        Change::Axis(1),
        Change::Spectrum(-1),
        Change::Spectrum(1),
        Change::Shift(-1),
        Change::Shift(1),
    ];

    fn shifts_as_allowed(pair: Pair) -> bool {
        let mut held = pair;
        held.set_shift(pair.shift);
        held == pair
    }

    /// Whatever keys come in whatever order, the draft never puts in more
    /// levels than the character has and every pair keeps a shift it allows;
    /// and the run does spend the whole budget, so the bound is met.
    #[test]
    fn no_run_of_keys_overspends_or_misshifts() {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut draft = [Pair::default(); 3];
        let mut peak = 0;
        for _ in 0..5000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let pick = (seed >> 33) as usize;
            draft = step(draft, pick % 3, CHANGES[(pick / 3) % CHANGES.len()], LEVEL);
            assert!(ActorAttributes::fits(&draft, LEVEL));
            assert!(draft.iter().all(|pair| shifts_as_allowed(*pair)));
            peak = peak.max(ActorAttributes::invested(&draft));
        }
        assert_eq!(peak, LEVEL);
    }

    /// A new character's build is empty, a draft of it never complete
    /// until every step it holds is placed, and the keys place them all.
    #[test]
    fn an_empty_build_takes_every_step_a_new_character_holds() {
        let fresh = ActorAttributes::default().at_level(NEW);
        let mut draft = fresh.pairs();
        assert_eq!(ActorAttributes::invested(&draft), 0);
        assert!(ActorAttributes::fits(&draft, NEW) && !ActorAttributes::is_complete(&draft, NEW));
        for placed in 0..NEW {
            assert!(!ActorAttributes::is_complete(&draft, NEW), "{placed} of {NEW} placed");
            let change = if placed % 2 == 0 { Change::Axis(-1) } else { Change::Spectrum(1) };
            draft = step(draft, placed as usize % 3, change, NEW);
        }
        assert!(ActorAttributes::is_complete(&draft, NEW));
        assert_eq!(step(draft, 0, Change::Axis(-1), NEW), draft, "and not one more");
    }

    /// With every level in, a change that puts one more in is refused, a
    /// change that takes one out is not, and a shift costs none.
    #[test]
    fn a_full_budget_refuses_only_what_grows_it() {
        let spent = [Pair::new(-3, 3, 0), Pair::default(), Pair::default()];
        assert_eq!(ActorAttributes::invested(&spent), LEVEL);
        for grows in [Change::Axis(-1), Change::Spectrum(1)] {
            assert_eq!(step(spent, 0, grows, LEVEL), spent);
            assert_eq!(step(spent, 1, grows, LEVEL), spent);
        }
        for frees in [Change::Axis(1), Change::Spectrum(-1)] {
            assert!(ActorAttributes::invested(&step(spent, 0, frees, LEVEL)) < LEVEL);
        }
        let shifted = step(spent, 0, Change::Shift(1), LEVEL);
        assert_ne!(shifted, spent);
        assert_eq!(ActorAttributes::invested(&shifted), LEVEL);
    }

    /// A pair leans from the side its axis committed to, toward the other,
    /// and a pair with no axis does not lean.
    #[test]
    fn a_shift_leans_away_from_the_committed_side() {
        let with_axis = |axis| [Pair::new(axis, 2, 0), Pair::default(), Pair::default()];
        let left = with_axis(-2);
        assert_eq!(step(left, 0, Change::Shift(-1), LEVEL), left);
        assert!(step(left, 0, Change::Shift(1), LEVEL)[0].shift > 0);
        let right = with_axis(2);
        assert_eq!(step(right, 0, Change::Shift(1), LEVEL), right);
        assert!(step(right, 0, Change::Shift(-1), LEVEL)[0].shift < 0);
        let balanced = with_axis(0);
        for by in [-1, 1] {
            assert_eq!(step(balanced, 0, Change::Shift(by), LEVEL), balanced);
        }
    }

    /// Narrowing the spectrum or taking the axis away brings a shift back
    /// inside what the pair then allows.
    #[test]
    fn narrowing_or_uncommitting_takes_the_shift_with_it() {
        let leaning = [Pair::new(-1, 3, 3), Pair::default(), Pair::default()];
        let narrowed = step(leaning, 0, Change::Spectrum(-1), LEVEL);
        assert!(narrowed[0].shift < leaning[0].shift);
        assert!(shifts_as_allowed(narrowed[0]));
        let uncommitted = step(leaning, 0, Change::Axis(1), LEVEL);
        assert_eq!(uncommitted[0].shift, 0);
    }

    /// The keys are each given once and none is one the panel already takes.
    #[test]
    fn the_keys_are_distinct_and_unclaimed() {
        let taken = [
            KeyCode::Numpad0,
            KeyCode::NumpadAdd,
            KeyCode::NumpadSubtract,
            KeyCode::NumpadDivide,
            KEYCODE_NEXT_PAIR,
            KEYCODE_APPLY,
        ];
        for (i, (key, _, _)) in KEYS.iter().enumerate() {
            assert!(!taken.contains(key));
            assert!(KEYS[i + 1..].iter().all(|(other, _, _)| other != key));
        }
    }
}
