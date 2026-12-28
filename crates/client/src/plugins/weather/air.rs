//! What is in the air: the rain, the snow, and what blows over an island while
//! neither falls. An island's biome is what there is to blow about
//! ([`Substance`]) and the season is how it moves ([`Stir`]), so the one is told
//! by what is seen and the other by what it does. Each comes to a [`Motes`],
//! and the box round the view (`super::Airborne`) draws any of them.

use bevy::color::LinearRgba;
use common::Biome;

/// How a mote is drawn, by its number in `shaders/airborne.wesl`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// A line along the way it goes, as long as it is fast, and a grain where
    /// it hardly goes.
    Streak,
    /// A round that faces the eye.
    Flake,
    /// A blade turning over as it goes.
    Leaf,
    /// A soft bank of dust or mist, `high` from its middle to its top, thinned
    /// away where it meets the ground.
    Puff { high: f32 },
    /// A light with a glow about it, which comes and goes `pulse` times a second,
    /// going out by `dims` of itself, and of which `by_day` are lit in full day.
    Spark { pulse: f32, dims: f32, by_day: f32 },
}

impl Shape {
    pub fn number(self) -> u32 {
        match self {
            Self::Streak => 0,
            Self::Flake => 1,
            Self::Leaf => 2,
            Self::Puff { .. } => 3,
            Self::Spark { .. } => 4,
        }
    }
}

/// One sort of thing adrift. Lengths are world units and speeds units a second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motes {
    pub shape: Shape,
    /// How far from the ground it is, over land; or none, for what is all about
    /// the view whatever is under it.
    pub over: Option<f32>,
    /// How many there are in the box, `super::DROPS` at most.
    pub many: f32,
    /// How fast the wind carries them, and how fast they fall: under nought, rise.
    pub wind: f32,
    pub fall: f32,
    /// Half a mote's width.
    pub wide: f32,
    /// How far each strays from its way.
    pub sway: f32,
    /// How far they come in gusts, none for an even stream, one for nothing between.
    pub gusts: f32,
    /// Each is one of these two in full light.
    pub colors: [LinearRgba; 2],
}

/// A shower's drops at its hardest. Their colour is the haze's, lighter.
pub const RAIN: Motes = Motes {
    shape: Shape::Streak,
    over: None,
    many: 6_000.0,
    wind: 3.0,
    fall: 14.0,
    wide: 0.02,
    sway: 0.0,
    gusts: 0.0,
    colors: [rgba(1.3, 1.3, 1.3, 0.35); 2],
};

pub const SNOW: Motes = Motes {
    shape: Shape::Flake,
    fall: 1.5,
    wide: 0.07,
    sway: 0.25,
    colors: [rgba(0.9, 0.92, 0.95, 0.9); 2],
    ..RAIN
};

const fn rgba(red: f32, green: f32, blue: f32, alpha: f32) -> LinearRgba {
    LinearRgba::new(red, green, blue, alpha)
}

/// How a season moves the air, the same over every island: what is light goes
/// wholly by it.
struct Stir {
    wind: f32,
    fall: f32,
    sway: f32,
    gusts: f32,
}

/// By the season's place in `common_bevy::systems::SEASONS`.
const STIRS: [Stir; 5] = [
    // Thaw: it rises and floats.
    Stir { wind: 1.4, fall: -0.5, sway: 0.9, gusts: 0.0 },
    // Blaze: it hangs.
    Stir { wind: 0.35, fall: 0.0, sway: 0.35, gusts: 0.0 },
    // Ash: it blows.
    Stir { wind: 14.0, fall: 0.5, sway: 0.3, gusts: 0.9 },
    // Freeze: it falls and settles.
    Stir { wind: 0.7, fall: 0.9, sway: 0.4, gusts: 0.0 },
    // The leap season: a gale.
    Stir { wind: 20.0, fall: 0.0, sway: 0.5, gusts: 1.0 },
];

/// Something of a biome's that the air takes up.
struct Substance {
    shape: Shape,
    /// How far from the ground it gets.
    over: f32,
    wide: f32,
    /// How far it goes as the air does, one for wholly.
    light: f32,
    /// How fast it falls and how far it strays of itself, in still air.
    falls: f32,
    strays: f32,
    /// How many there are in each season.
    many: [f32; 5],
    colors: [LinearRgba; 2],
}

/// What the air is full of over an island of `biome` in fair weather, `season` being
/// its place in `common_bevy::systems::SEASONS`: `super::BLOWN` sorts at most.
pub fn blown(biome: Biome, season: usize) -> impl Iterator<Item = Motes> {
    let stir = &STIRS[season];
    substances(biome).iter().filter(move |of| of.many[season] > 0.0).map(move |of| Motes {
        shape: of.shape,
        over: Some(of.over),
        many: of.many[season],
        wind: of.light * stir.wind,
        fall: of.falls + of.light * stir.fall,
        wide: of.wide,
        sway: of.strays + of.light * stir.sway,
        gusts: of.light.min(1.0) * stir.gusts,
        colors: of.colors,
    })
}

fn substances(biome: Biome) -> &'static [Substance] {
    match biome {
        Biome::Meadow => const { &[
            // Petals, and the seeds and the leaves that come after them.
            Substance { shape: Shape::Leaf, over: 10.0, wide: 0.13, light: 0.9, falls: 0.1, strays: 0.0, many: [1_300.0, 0.0, 0.0, 0.0, 0.0], colors: [rgba(1.60, 0.62, 0.95, 1.0), rgba(1.60, 1.35, 1.25, 1.0)] },
            Substance { shape: Shape::Flake, over: 9.0, wide: 0.07, light: 1.0, falls: 0.0, strays: 0.4, many: [150.0, 900.0, 200.0, 0.0, 0.0], colors: [rgba(1.30, 1.25, 0.95, 0.9); 2] },
            Substance { shape: Shape::Leaf, over: 12.0, wide: 0.17, light: 0.7, falls: 0.3, strays: 0.1, many: [0.0, 0.0, 1_600.0, 250.0, 900.0], colors: [rgba(1.45, 0.52, 0.08, 1.0), rgba(1.10, 0.22, 0.06, 1.0)] },
        ] },
        Biome::Marsh => const { &[
            // Mist off the water, and fireflies, which go where they will.
            Substance { shape: Shape::Puff { high: 1.6 }, over: 2.0, wide: 6.0, light: 0.4, falls: 0.0, strays: 0.0, many: [170.0, 40.0, 60.0, 120.0, 60.0], colors: [rgba(0.80, 0.90, 0.84, 0.22); 2] },
            Substance { shape: Shape::Spark { pulse: 0.35, dims: 1.0, by_day: 0.4 }, over: 5.0, wide: 0.32, light: 0.08, falls: 0.0, strays: 1.2, many: [1_200.0, 3_000.0, 500.0, 0.0, 0.0], colors: [rgba(0.72, 1.0, 0.22, 1.0), rgba(0.95, 0.95, 0.30, 1.0)] },
        ] },
        Biome::Pinewood => const { &[
            // Pollen, and needles.
            Substance { shape: Shape::Flake, over: 12.0, wide: 0.05, light: 1.0, falls: 0.0, strays: 0.3, many: [2_600.0, 900.0, 0.0, 0.0, 0.0], colors: [rgba(1.50, 1.25, 0.30, 0.9); 2] },
            Substance { shape: Shape::Leaf, over: 16.0, wide: 0.12, light: 0.6, falls: 0.7, strays: 0.1, many: [150.0, 250.0, 1_800.0, 700.0, 1_500.0], colors: [rgba(1.10, 0.66, 0.10, 1.0), rgba(0.42, 0.24, 0.09, 1.0)] },
        ] },
        Biome::Highland => const { &[
            // The down of bog cotton, and heather, its bloom and then its sprigs.
            Substance { shape: Shape::Flake, over: 8.0, wide: 0.05, light: 1.0, falls: 0.0, strays: 0.3, many: [450.0, 0.0, 0.0, 0.0, 0.0], colors: [rgba(1.30, 1.10, 0.75, 0.9); 2] },
            Substance { shape: Shape::Flake, over: 4.0, wide: 0.05, light: 0.9, falls: 0.0, strays: 0.2, many: [0.0, 2_200.0, 0.0, 0.0, 0.0], colors: [rgba(0.95, 0.45, 0.80, 0.9), rgba(1.40, 1.05, 0.50, 0.9)] },
            Substance { shape: Shape::Leaf, over: 6.0, wide: 0.10, light: 0.8, falls: 0.2, strays: 0.1, many: [0.0, 0.0, 2_400.0, 250.0, 2_000.0], colors: [rgba(0.75, 0.24, 0.62, 1.0), rgba(0.70, 0.46, 0.16, 1.0)] },
        ] },
        Biome::Savanna => const { &[
            // The red earth, and chaff off the dry grass.
            Substance { shape: Shape::Puff { high: 1.6 }, over: 2.2, wide: 5.0, light: 0.5, falls: 0.0, strays: 0.0, many: [20.0, 110.0, 150.0, 0.0, 170.0], colors: [rgba(0.90, 0.54, 0.28, 0.20); 2] },
            Substance { shape: Shape::Leaf, over: 5.0, wide: 0.10, light: 0.7, falls: 0.0, strays: 0.1, many: [500.0, 700.0, 2_000.0, 350.0, 2_000.0], colors: [rgba(1.40, 1.05, 0.34, 1.0), rgba(0.90, 0.56, 0.18, 1.0)] },
        ] },
        Biome::Desert => const { &[
            // Dust, and sand.
            Substance { shape: Shape::Puff { high: 2.2 }, over: 3.0, wide: 7.0, light: 0.8, falls: 0.0, strays: 0.0, many: [15.0, 130.0, 170.0, 0.0, 200.0], colors: [rgba(0.96, 0.76, 0.48, 0.28); 2] },
            Substance { shape: Shape::Streak, over: 2.6, wide: 0.028, light: 1.15, falls: 0.0, strays: 0.0, many: [900.0, 700.0, 6_000.0, 150.0, 6_000.0], colors: [rgba(1.50, 1.28, 0.90, 0.9), rgba(0.70, 0.40, 0.17, 0.9)] },
        ] },
        Biome::Cinder => const { &[
            // Ash, and embers, whose own heat carries them up.
            Substance { shape: Shape::Flake, over: 18.0, wide: 0.06, light: 0.8, falls: 0.0, strays: 0.2, many: [400.0, 900.0, 2_800.0, 3_500.0, 2_800.0], colors: [rgba(0.62, 0.60, 0.60, 0.9), rgba(0.30, 0.28, 0.28, 0.9)] },
            Substance { shape: Shape::Spark { pulse: 1.3, dims: 0.6, by_day: 1.0 }, over: 14.0, wide: 0.20, light: 0.45, falls: -1.3, strays: 0.4, many: [900.0, 1_600.0, 1_000.0, 250.0, 1_600.0], colors: [rgba(1.0, 0.30, 0.04, 1.0), rgba(1.0, 0.58, 0.12, 1.0)] },
        ] },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every biome's air is its own in every season, and no season leaves one as
    /// another did; and the boxes round the view hold all of it.
    #[test]
    fn a_biome_and_a_season_are_each_told_by_the_air() {
        let mut met: Vec<Vec<Motes>> = Vec::new();
        for biome in Biome::ALL {
            for season in 0..STIRS.len() {
                let air: Vec<Motes> = blown(biome, season).collect();
                assert!(!air.is_empty() && air.len() <= super::super::BLOWN, "{biome:?} in {season}");
                assert!(air.iter().all(|motes| motes.many <= super::super::DROPS as f32 && motes.wind > 0.0), "{biome:?} in {season}");
                assert!(!met.contains(&air), "{biome:?} in {season}");
                met.push(air);
            }
        }
    }
}
