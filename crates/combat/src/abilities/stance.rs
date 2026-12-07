use bevy::prelude::*;
use common_bevy::{
    components::{status::{Stance, Status, Timed}, Loc},
    tuning::Tuning,
};
use qrz::Qrz;

use super::{Abilities, Cast};
use crate::landing;

/// What a Surge's user has moved since it began: the tiles, and where it
/// last stood. The server's alone; the status says a Surge holds.
#[derive(Clone, Component, Copy, Debug)]
pub struct Surged {
    pub tiles: u8,
    pub last: Qrz,
}

/// A stance: a while of something on its user ([`timed`]), taken at once
/// and ending the stance it held (`Status::take`).
pub fn take(abilities: &mut Abilities, cast: &Cast) {
    let tuning = *abilities.tuning;
    let Some(stance) = Stance::of(cast.ability) else { return };
    let timed = timed(&tuning, stance, cast.strength);
    landing::update(cast.ent, &mut abilities.statuses, &mut abilities.commands, &mut abilities.writer, |status| {
        status.take(stance, timed);
    });
    if stance == Stance::Surge {
        abilities.commands.entity(cast.ent).try_insert(Surged { tiles: 0, last: *cast.loc });
    }
}

/// `stance` as it is taken at `strength` (`Cast::strength`), what it
/// gives and how long it lasts: what it gives is that much of its own
/// number, and how long is the same for every build.
///
/// - Perfect Stride: runs `Tuning::stride_speed` faster.
/// - Bloodlust: `Tuning::bloodlust_share` of the damage its attacks land
///   comes back as health (`Abilities::land`).
/// - Brace: no hold, slow, root or pin takes and no drag moves it
///   (`Status::is_braced`); it lifts none already on it.
/// - Surge: each tile it moves, walking or carried by a skill, adds
///   `Tuning::surge_per_tile` to its next skill strike, which spends it
///   (`Abilities::attack`).
/// - Vigil: every attack from outside its arc is blocked
///   (`Abilities::attack`).
/// - Lurk: no foe beyond its reach sees it (`targeting::unseen`); its
///   first attack ends it, a skill landing `Tuning::lurk_ambush` harder
///   (`Abilities::attack`).
pub fn timed(tuning: &Tuning, stance: Stance, strength: f32) -> Timed {
    match stance {
        Stance::PerfectStride => Timed { pace: 1.0 + tuning.stride_speed * strength, remaining: tuning.stride_secs },
        Stance::Bloodlust => Timed { pace: tuning.bloodlust_share * strength, remaining: tuning.bloodlust_secs },
        Stance::Brace => Timed { pace: 1.0, remaining: tuning.brace_secs },
        Stance::Surge => Timed { pace: tuning.surge_per_tile * strength, remaining: tuning.surge_secs },
        Stance::Vigil => Timed { pace: 1.0, remaining: tuning.vigil_secs },
        Stance::Lurk => Timed { pace: tuning.lurk_ambush * strength, remaining: tuning.lurk_secs },
    }
}

/// Counts the tiles each surging actor moves as it moves them.
pub fn count(mut query: Query<(&Loc, &Status, &mut Surged), Changed<Loc>>) {
    for (&loc, status, mut surged) in &mut query {
        if status.surging() <= 0.0 {
            continue;
        }
        let moved = surged.last.flat_distance(&loc).max(0) as u32;
        surged.tiles = (surged.tiles as u32 + moved).min(u8::MAX as u32) as u8;
        surged.last = *loc;
    }
}
