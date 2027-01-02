//! What an admin may have changed of a player's character, from the admin
//! console. It is asked for as a row of the store's `adjustment` table, the
//! last of each kind standing, and is the server's to make: a character in
//! the world is written from there, over anything changed in the store.

/// A change to one player's character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adjustment {
    /// It is of this level, with nothing earned toward the next.
    Level(u32),
    /// It stands at the haven.
    Haven,
}

impl Adjustment {
    /// The number the store keeps its kind by, given once and never again.
    pub fn id(self) -> i32 {
        match self {
            Adjustment::Level(_) => 1,
            Adjustment::Haven => 2,
        }
    }

    /// What is kept beside its number.
    pub fn value(self) -> i32 {
        match self {
            Adjustment::Level(level) => level as i32,
            Adjustment::Haven => 0,
        }
    }

    /// The adjustment kept by that number with that value; none where this
    /// build has none such.
    pub fn of(id: i32, value: i32) -> Option<Self> {
        match id {
            1 => u32::try_from(value).ok().filter(|level| (1..=crate::level::CAP).contains(level)).map(Adjustment::Level),
            2 => Some(Adjustment::Haven),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_adjustment_is_read_as_it_was_kept() {
        for adjustment in [Adjustment::Level(1), Adjustment::Level(crate::level::CAP), Adjustment::Haven] {
            assert_eq!(Adjustment::of(adjustment.id(), adjustment.value()), Some(adjustment));
        }
        let level = Adjustment::Level(1).id();
        for (id, value) in [(level, 0), (level, -1), (level, crate::level::CAP as i32 + 1), (0, 0)] {
            assert_eq!(Adjustment::of(id, value), None, "{id} of {value}");
        }
    }
}
