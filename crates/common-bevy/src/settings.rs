//! The settings in force (`common::settings`): on the server as the store
//! has them, a cold one as it was when the server started; on a client
//! as the server tells of them.

use std::time::Duration;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

pub use common::settings::{Setting, Unit};

/// How many settings there are.
const COUNT: usize = Setting::ALL.len();

/// Every setting's value, as it is in force. It crosses the wire as a
/// list, since serde writes no array past 32 long.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "Vec<i32>", try_from = "Vec<i32>")]
pub struct Settings([i32; COUNT]);

impl Default for Settings {
    fn default() -> Self {
        Self(Setting::ALL.map(Setting::default))
    }
}

impl From<Settings> for Vec<i32> {
    fn from(settings: Settings) -> Self {
        settings.0.to_vec()
    }
}

impl TryFrom<Vec<i32>> for Settings {
    type Error = String;

    fn try_from(told: Vec<i32>) -> Result<Self, String> {
        told.try_into().map(Self).map_err(|told: Vec<i32>| format!("told of {} settings, and this build has {COUNT}", told.len()))
    }
}

impl Settings {
    pub fn get(&self, setting: Setting) -> i32 {
        self.0[setting as usize]
    }

    /// A setting in hundredths ([`Unit::Percent`]), as the share it is.
    pub fn share(&self, setting: Setting) -> f32 {
        self.get(setting) as f32 / 100.0
    }

    /// A setting that is a length of time ([`Unit::Time`]). Panics on one
    /// that is not.
    pub fn lasts(&self, setting: Setting) -> Duration {
        let Unit::Time { ms, .. } = setting.unit() else { panic!("{setting:?} is no length of time") };
        Duration::from_millis(self.get(setting).max(0) as u64 * ms)
    }

    /// Sets `setting` to `value`, held within its range.
    pub fn set(&mut self, setting: Setting, value: i32) {
        self.0[setting as usize] = setting.held(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_stands_within_its_range_however_it_is_set() {
        let mut settings = Settings::default();
        for setting in Setting::ALL {
            let (least, most) = setting.range();
            settings.set(setting, i32::MAX);
            assert_eq!(settings.get(setting), most);
            settings.set(setting, i32::MIN);
            assert_eq!(settings.get(setting), least);
        }
    }

    #[test]
    fn the_settings_come_off_the_wire_as_they_went_on() {
        let mut settings = Settings::default();
        settings.set(Setting::GlideSink, 900);
        let told: Vec<i32> = settings.into();
        assert_eq!(Settings::try_from(told.clone()), Ok(settings));
        assert!(Settings::try_from(told[1..].to_vec()).is_err(), "another build's are refused");
    }
}
