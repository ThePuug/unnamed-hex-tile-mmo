//! How long a player's rise is and how its points are written, for the game
//! that gives it and the admin console that reads it.

/// The level a player's rise ends at.
pub const CAP: u32 = 30;

/// The points the level after `level` takes, by its square: `each` times
/// that (`Setting::LevelExperience`). None at the last.
pub fn needed(level: u32, each: u32) -> Option<u32> {
    (level < CAP).then(|| (level * level).max(1) * each)
}

/// `points` as they are written, a mark at each thousand.
pub fn written(points: u32) -> String {
    let digits = points.to_string();
    digits.chars().enumerate().flat_map(|(at, digit)| (at > 0 && (digits.len() - at) % 3 == 0).then_some(',').into_iter().chain([digit])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_are_marked_at_each_thousand() {
        assert_eq!([0, 950, 1_000, 25_000, 2_138_750].map(written), ["0", "950", "1,000", "25,000", "2,138,750"]);
    }
}
