//! What players say, told to those who see them.

use std::{collections::HashMap, time::Duration};

use bevy::prelude::*;
use common_bevy::message::{Do, Event, Try};

/// How many lines one may say at once, and how long until it may say one
/// more.
const AT_ONCE: u32 = 6;
const EACH: Duration = Duration::from_secs(1);

/// What one who speaks has yet to wait for what it has said: a line costs
/// `EACH`, and it speaks while that comes to no more than `AT_ONCE` of them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Said {
    until: Duration,
}

impl Said {
    /// Whether one more may be said at `now`, which it then has been.
    fn speaks(&mut self, now: Duration) -> bool {
        let until = self.until.max(now) + EACH;
        let may = until - now <= EACH * AT_ONCE;
        if may {
            self.until = until;
        }
        may
    }
}

/// Tells each line said to whoever holds its speaker, but for what one says
/// too fast, which no one hears.
pub fn try_say(mut reader: MessageReader<Try>, mut writer: MessageWriter<Do>, time: Res<Time<Real>>, mut speakers: Local<HashMap<Entity, Said>>) {
    let now = time.elapsed();
    speakers.retain(|_, said| said.until > now);
    for Try { event } in reader.read() {
        let Event::Say { ent, line } = event else { continue };
        if speakers.entry(*ent).or_default().speaks(now) {
            writer.write(Do { event: Event::Say { ent: *ent, line: line.clone() } });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_who_says_too_much_waits() {
        let mut said = Said::default();
        let now = Duration::from_secs(100);
        assert!((0..AT_ONCE).all(|_| said.speaks(now)), "a few at once");
        assert!(!said.speaks(now) && !said.speaks(now), "and then no more");
        assert!(said.speaks(now + EACH), "but one for each wait");
        assert!(!said.speaks(now + EACH));
        let later = now + EACH * 60;
        assert_eq!((0..100).filter(|_| said.speaks(later)).count(), AT_ONCE as usize, "waiting longer saves up no more");
    }
}
