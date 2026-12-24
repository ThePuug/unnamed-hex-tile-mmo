//! How a character looks, of what the assets let its people have
//! (`common::look`). The design is `design/characters.md` in the internal
//! repo.

use bevy::prelude::*;
use common::look::{self as table, Shape, Targets, Tint, PEOPLES, SLIDERS};
use serde::{Deserialize, Serialize};

use super::equipment::Piece;

/// How many steps a slider takes from the body as modelled to its end,
/// either way.
pub const STEPS: i8 = 5;

/// What of a voice is its character's to choose, in the order
/// [`Look::voice`] has them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Trait {
    /// From deep to high.
    Pitch,
    /// From clear to airy.
    Breath,
    /// From slow to quick.
    Pace,
    /// From flat to lively.
    Lilt,
}

impl Trait {
    pub const ALL: [Trait; 4] = [Trait::Pitch, Trait::Breath, Trait::Pace, Trait::Lilt];

    /// The number a store keeps it by, its own for good.
    pub fn id(self) -> u32 {
        match self {
            Trait::Pitch => 1,
            Trait::Breath => 2,
            Trait::Pace => 3,
            Trait::Lilt => 4,
        }
    }
}

/// A people a character is of, by the number a store keeps it by. It
/// picks the character's body.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub struct People(u8);

impl Default for People {
    fn default() -> Self {
        People(PEOPLES[0].id)
    }
}

impl People {
    /// Every people, in the order the assets declare them.
    pub fn all() -> impl Iterator<Item = People> {
        PEOPLES.iter().map(|people| People(people.id))
    }

    /// The people whose body is `body`, the stem of its rig.
    pub fn of_body(body: &str) -> Option<People> {
        PEOPLES.iter().find(|people| people.body == body).map(|people| People(people.id))
    }

    /// The people kept as `id`, or none where the assets no longer
    /// declare it.
    pub fn kept_as(id: u32) -> Option<People> {
        PEOPLES.iter().find(|people| people.id as u32 == id).map(|people| People(people.id))
    }

    pub fn id(self) -> u32 {
        self.0 as u32
    }

    /// What one of it may have: of the first people where the wire named
    /// one there is not.
    pub fn declared(self) -> &'static table::People {
        PEOPLES.iter().find(|people| people.id == self.0).unwrap_or(&PEOPLES[0])
    }

    /// The stem of its body's rig under `actors/`.
    pub fn body(self) -> &'static str {
        self.declared().body
    }

    /// The body its pieces are cut for.
    pub fn cut(self) -> &'static str {
        self.declared().cut
    }
}

/// A character's look: one of each thing its people may have, by the
/// thing's own number, and how far along each of its people's sliders it
/// stands, in the order they are declared, in steps of [`STEPS`] either
/// way; and, in such steps from the middle of its people's, its voice.
/// Server authority, sent to every client that sees the actor. One
/// that crossed the wire from a client is anything until it is
/// [`Look::fitted`].
#[derive(Clone, Component, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Look {
    pub people: People,
    pub face: u8,
    pub build: u8,
    pub skin: u8,
    pub iris: u8,
    pub dye: u8,
    pub ink: u8,
    pub hair: Option<Piece>,
    pub beard: Option<Piece>,
    pub tail: Option<Piece>,
    pub marking: Option<Piece>,
    pub slides: [i8; SLIDERS],
    pub voice: [i8; Trait::ALL.len()],
}

fn tint(of: &'static [Tint], id: u8) -> &'static Tint {
    of.iter().find(|tint| tint.id == id).unwrap_or(&of[0])
}

fn shape(of: &'static [Shape], id: u8) -> &'static Shape {
    of.iter().find(|shape| shape.id == id).unwrap_or(&of[0])
}

impl Look {
    /// The first of everything `people` may have, without hair, a beard, a
    /// tail or a marking, every slider and its voice in the middle.
    pub fn plain(people: People) -> Look {
        Look { people, ..default() }.fitted()
    }

    /// This look as its people may have it: a thing the people has not is
    /// its first of that kind, hair and what else is a piece that it has not
    /// is none, and a slider stops at its end. Every look has one, whatever sent it.
    pub fn fitted(self) -> Look {
        let of = self.people.declared();
        let listed = |piece: Option<Piece>, names: &[&str]| piece.filter(|piece| names.iter().any(|name| Piece::called(name) == Some(*piece)));
        let mut slides = [0; SLIDERS];
        for (at, _) in of.sliders.iter().enumerate() {
            slides[at] = self.slides[at].clamp(-STEPS, STEPS);
        }
        Look {
            people: People(of.id),
            face: shape(of.faces, self.face).id,
            build: shape(of.builds, self.build).id,
            skin: tint(of.skins, self.skin).id,
            iris: tint(of.irises, self.iris).id,
            dye: tint(of.dyes, self.dye).id,
            ink: tint(of.inks, self.ink).id,
            hair: listed(self.hair, of.hair),
            beard: listed(self.beard, of.beards),
            tail: listed(self.tail, of.tails),
            marking: listed(self.marking, of.markings),
            slides,
            voice: self.voice.map(|steps| steps.clamp(-STEPS, STEPS)),
        }
    }

    /// This look on a body of `people`: a face, a build and a colour go
    /// over by their number, which is one of the people's own, and a slider
    /// both have, by the target it moves. A number names another thing to
    /// each people's sliders, so one's mouth is not the other's ears.
    pub fn as_one_of(self, people: People) -> Look {
        let (from, to) = (self.people.declared(), people.declared());
        let mut slides = [0; SLIDERS];
        for (at, slider) in to.sliders.iter().enumerate() {
            slides[at] = from.sliders.iter().position(|was| was.morph == slider.morph).map_or(0, |was| self.slides[was]);
        }
        Look { people, slides, ..self }.fitted()
    }

    /// One of the looks its people may have, the same for a seed each
    /// time and unlike for the next one.
    pub fn drawn_as(people: People, seed: u64) -> Look {
        let of = people.declared();
        let mut draws = Draws(seed);
        let mut slides = [0; SLIDERS];
        // The sum of two draws, so that most stand near the middle
        let slid = |draws: &mut Draws| {
            let half = STEPS as usize + 1;
            (draws.below(half) + draws.below(half)) as i8 - STEPS
        };
        for slide in slides.iter_mut().take(of.sliders.len()) {
            *slide = slid(&mut draws);
        }
        let piece = |names: &[&str], at: usize| names.get(at).and_then(|name| Piece::called(name));
        let look = Look {
            people,
            face: of.faces[draws.below(of.faces.len())].id,
            build: of.builds[draws.below(of.builds.len())].id,
            skin: of.skins[draws.below(of.skins.len())].id,
            iris: of.irises[draws.below(of.irises.len())].id,
            dye: of.dyes[draws.below(of.dyes.len())].id,
            ink: of.inks[draws.below(of.inks.len())].id,
            // Past the last is none: one in so many bald or without a tail,
            // and as many clean-shaven, or unmarked, as not
            hair: piece(of.hair, draws.below(of.hair.len() + 1)),
            beard: piece(of.beards, draws.below(2 * of.beards.len())),
            tail: piece(of.tails, draws.below(of.tails.len() + 1)),
            marking: piece(of.markings, draws.below(2 * of.markings.len())),
            slides,
            voice: std::array::from_fn(|_| slid(&mut draws)),
        };
        look.fitted()
    }

    /// One of the looks there are, of any people ([`Look::drawn_as`]).
    pub fn drawn(seed: u64) -> Look {
        // The people from a run of its own, or every seed of one people
        // would draw alike from there on
        let at = Draws(!seed).below(PEOPLES.len());
        Look::drawn_as(People(PEOPLES[at].id), seed)
    }

    /// How far on the morph target `name` stands, on the body or on a piece
    /// it wears: as far as the people, the look's face and its build have it
    /// and, by its steps, each slider, together; not at all where none names
    /// it.
    pub fn weight(&self, name: &str) -> f32 {
        let of = self.people.declared();
        let by = |targets: Targets| targets.iter().find(|(target, _)| *target == name).map_or(0.0, |&(_, by)| by);
        let whole = by(of.targets) + by(shape(of.faces, self.face).targets) + by(shape(of.builds, self.build).targets);
        of.sliders.iter().zip(self.slides).fold(whole, |sum, (slider, steps)| sum + by(slider.targets) * steps as f32 / STEPS as f32)
    }

    /// The colour the look gives the material named `material`, linear
    /// RGB, on its body or its hair; none for one that keeps its own.
    pub fn colour(&self, material: &str) -> Option<[f32; 3]> {
        let of = self.people.declared();
        [tint(of.skins, self.skin), tint(of.irises, self.iris), tint(of.dyes, self.dye), tint(of.inks, self.ink)]
            .iter()
            .find_map(|tint| tint.colours.iter().find(|(name, _)| *name == material).map(|&(_, rgb)| rgb))
    }
}

/// Numbers from a seed, the same on every machine and spread evenly.
struct Draws(u64);

impl Draws {
    /// One of `count`, from 0; 0 of none.
    fn below(&mut self, count: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((x ^ (x >> 31)) % count.max(1) as u64) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever a client sends is a look its people may have, and a look
    /// that is one already is left as it is.
    #[test]
    fn any_look_is_fitted_to_its_people() {
        let garment = Piece::all().find(|piece| piece.set().kind.is_item());
        let wild = Look { people: People(250), face: 250, build: 250, skin: 250, iris: 250, dye: 250, ink: 250, hair: garment, beard: garment, tail: garment, marking: garment, slides: [i8::MIN; SLIDERS], voice: [i8::MIN; 4] };
        let fitted = wild.fitted();
        assert!(People::all().any(|people| people == fitted.people));
        assert_eq!([fitted.hair, fitted.beard, fitted.tail, fitted.marking], [None; 4], "no garment is hair");
        assert!(fitted.slides.iter().chain(&fitted.voice).all(|step| (-STEPS..=STEPS).contains(step)));
        for seed in 0..200 {
            let look = Look::drawn(seed);
            assert_eq!(look.fitted(), look, "seed {seed}");
        }
    }

    #[test]
    fn a_seed_draws_one_look_and_the_next_another() {
        let looks: Vec<Look> = (0..32).map(Look::drawn).collect();
        assert_eq!(looks, (0..32).map(Look::drawn).collect::<Vec<_>>());
        assert!(looks.windows(2).all(|pair| pair[0] != pair[1]));
    }

    /// A target stands where the look has it and nowhere for the looks
    /// that do not name it, so one face never lies over another.
    #[test]
    fn one_face_and_one_build_are_on_at_a_time() {
        for people in People::all() {
            let of = people.declared();
            for face in of.faces {
                let look = Look { face: face.id, ..Look::plain(people) };
                let on = of.faces.iter().filter_map(|shape| shape.morph).filter(|morph| look.weight(morph) != 0.0).count();
                assert_eq!(on, face.morph.iter().count());
            }
            for (at, slider) in of.sliders.iter().enumerate() {
                let mut look = Look::plain(people);
                assert_eq!(look.weight(slider.morph), 0.0);
                look.slides[at] = -STEPS;
                assert_eq!(look.weight(slider.morph), -1.0);
            }
        }
    }

    /// A kin's pieces, cut for the body it is kin of, are in its own shape
    /// whatever else its look is, and never in another's.
    #[test]
    fn a_kin_wears_its_own_shape_of_a_piece() {
        for people in People::all() {
            for other in People::all().filter(|other| other.body() != other.cut()) {
                let stood = Look::drawn_as(people, 3).weight(other.body());
                assert_eq!(stood, if people == other { 1.0 } else { 0.0 }, "{} on {}", other.body(), people.body());
            }
        }
    }

    /// Turned to another people, a look is one that people may have.
    #[test]
    fn a_look_turns_from_one_people_to_another() {
        for from in People::all() {
            for to in People::all() {
                let was = Look::drawn_as(from, 7);
                let look = was.as_one_of(to);
                assert_eq!(look.people, to);
                assert_eq!(look, look.fitted());
                for (at, slider) in to.declared().sliders.iter().enumerate() {
                    let shared = from.declared().sliders.iter().any(|had| had.morph == slider.morph);
                    assert_eq!(look.slides[at] as f32, if shared { was.weight(slider.morph) * STEPS as f32 } else { 0.0 }, "{}", slider.morph);
                }
            }
        }
    }
}
