//! The numbers an admin may change without a build. They are rows of the
//! store's `setting` table, each by its number, and are changed there by
//! the admin console (`crates/console`), with or without a server
//! running. The server, which the console starts and stops, reads them
//! as it starts and hears of each change.
//!
//! A setting is hot or cold ([`Setting::hot`]). A hot one is read from
//! `common_bevy::settings::Settings` each time it is used, so a change
//! holds within a frame of being made, on the server and on every
//! client. A cold one is read once, as the server starts: a change waits
//! for the next start. A setting may be hot only where nothing built
//! from it is kept around, or what was built and what is built next
//! disagree.

use serde::{Deserialize, Serialize};

/// One number an admin may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Setting {
    /// How many dens stand on the compass at once: the nearest of those
    /// the server has told of.
    DensShown,
    /// How far a player is told of a den from, in tiles.
    DenSight,
    /// How many tenths as fast settlers come and work: 10 is as fast as
    /// the game is made, 5 half as fast, 1000 a hundred times.
    SettlerHaste,
    /// How many players every hearth counts as at home besides those
    /// who are.
    HearthPlayers,
    /// How many clients the server takes at once.
    PlayerSlots,
    /// Whether materials are provided, 1, or gathered, 0: a build by hand
    /// is given exactly what it takes as it is asked for, and a camp what
    /// its hub's plans still lack as it is hailed or given a plan.
    FreeMaterials,
    /// How many minutes of the calendar the country takes to give way a
    /// level to a hub.
    LevelMinutes,
}

/// The furthest a den is drawn from, in tiles: the outer edge of the
/// level past the first summary level, the last a den's model stands on.
pub const DEN_REACH: i32 = {
    // A tile's centre is √3 radii from the next.
    let edge = crate::summary::threshold_horiz(crate::summary::LOD_LEVELS[2]);
    (edge / (crate::grid::HEX_RADIUS * 1.732_050_8)).ceil() as i32
};

impl Setting {
    /// Every setting, in the order a `Settings` holds them and the
    /// admin console lists them.
    pub const ALL: [Setting; 7] = [Setting::DensShown, Setting::DenSight, Setting::SettlerHaste, Setting::HearthPlayers, Setting::PlayerSlots, Setting::FreeMaterials, Setting::LevelMinutes];

    /// The number the store keeps it by: given once and never again, so
    /// a rename or a new order of [`Setting::ALL`] keeps it.
    pub fn id(self) -> i32 {
        match self {
            Setting::DensShown => 1,
            Setting::DenSight => 2,
            // 3 is given: the haste in whole times, a row a store may still hold
            Setting::SettlerHaste => 9,
            Setting::HearthPlayers => 4,
            Setting::PlayerSlots => 5,
            Setting::FreeMaterials => 6,
            // 7 is given: a level's length in hours, a row a store may still hold
            Setting::LevelMinutes => 8,
        }
    }

    /// The setting the store keeps by `id`, where this build has it.
    pub fn of(id: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|setting| setting.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Setting::DensShown => "Dens on the Compass",
            Setting::DenSight => "Den Sight",
            Setting::SettlerHaste => "Settler Haste",
            Setting::HearthPlayers => "Players per Hearth",
            Setting::PlayerSlots => "Player Slots",
            Setting::FreeMaterials => "Free Materials",
            Setting::LevelMinutes => "Minutes a Level",
        }
    }

    /// What it does, in a line.
    pub fn says(self) -> &'static str {
        match self {
            Setting::DensShown => "How many dens the compass pins, nearest first",
            Setting::DenSight => "How far away a player learns of a den",
            Setting::SettlerHaste => "How fast settlers arrive and work",
            Setting::HearthPlayers => "Extra players counted as at home at every hearth",
            Setting::PlayerSlots => "How many clients may be connected at once",
            Setting::FreeMaterials => "Disable material requirements for hubs",
            Setting::LevelMinutes => "How long a hub takes to push the country around it back one level",
        }
    }

    /// What its number counts, or nothing for a switch.
    pub fn unit(self) -> &'static str {
        match self {
            Setting::DensShown => "dens",
            Setting::DenSight => "tiles",
            Setting::SettlerHaste => "tenths",
            Setting::HearthPlayers => "players",
            Setting::PlayerSlots => "clients",
            Setting::FreeMaterials => "",
            Setting::LevelMinutes => "minutes",
        }
    }

    /// Whether a change holds at once, for the server and every client.
    /// Otherwise it holds from the server's next start.
    pub fn hot(self) -> bool {
        !matches!(self, Setting::PlayerSlots)
    }

    /// What it is where no admin has changed it.
    pub fn default(self) -> i32 {
        match self {
            Setting::DensShown => 10,
            Setting::DenSight => DEN_REACH,
            Setting::SettlerHaste => 10,
            Setting::HearthPlayers => 0,
            Setting::PlayerSlots => 64,
            Setting::FreeMaterials => 0,
            Setting::LevelMinutes => 24 * 60,
        }
    }

    /// The least and the most it may be.
    pub fn range(self) -> (i32, i32) {
        match self {
            Setting::DensShown => (0, 50),
            // No den is drawn further out, so none is worth telling of
            Setting::DenSight => (0, DEN_REACH),
            Setting::SettlerHaste => (1, 1000),
            Setting::HearthPlayers => (0, 1000),
            // The transport takes no more
            Setting::PlayerSlots => (1, 1024),
            Setting::FreeMaterials => (0, 1),
            Setting::LevelMinutes => (1, 7 * 24 * 60),
        }
    }

    /// `value` held within its range.
    pub fn held(self, value: i32) -> i32 {
        let (least, most) = self.range();
        value.clamp(least, most)
    }
}

/// The store a server keeps to where `DATABASE_URL` names none: a role
/// and a database of its own on the machine's PostgreSQL, made once by
/// `CREATE ROLE mmo LOGIN PASSWORD 'mmo' CREATEDB` and
/// `CREATE DATABASE mmo OWNER mmo`.
pub const LOCAL_STORE: &str = "postgres://mmo:mmo@localhost:5432/mmo";

/// Where the store is: for the server, and for the admin console that
/// changes its settings there.
pub fn store_url() -> String {
    std::env::var("DATABASE_URL").unwrap_or_else(|_| LOCAL_STORE.to_owned())
}

/// The store's channel a server listens on: a setting changed.
pub const SETTING_CHANNEL: &str = "setting";

/// Set in the environment of a server the admin console started. A
/// server finds it or does not run: the console is the one thing that
/// starts a server, holds it as its child and stops it.
pub const CONSOLE_ENV: &str = "MMO_ADMIN_CONSOLE";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_is_held_in_its_place_and_kept_by_a_number_of_its_own() {
        for (place, setting) in Setting::ALL.into_iter().enumerate() {
            assert_eq!(setting as usize, place, "{setting:?} stands where a Settings holds it");
            assert_eq!(Setting::of(setting.id()), Some(setting));
        }
    }

    #[test]
    fn a_setting_starts_within_its_range() {
        for setting in Setting::ALL {
            let (least, most) = setting.range();
            assert!((least..=most).contains(&setting.default()), "{setting:?} starts within its range");
            assert_eq!(setting.held(i32::MAX), most);
            assert_eq!(setting.held(i32::MIN), least);
        }
    }
}
