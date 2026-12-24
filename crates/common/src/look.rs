//! What a character may look like, as the asset build declares it
//! (`actors/looks.json`). A people is a body and everything one of it may
//! have. A look is weights on morph targets, that body's and those of what
//! it wears, colours for its materials and the hair it wears, so every look
//! plays the body's clips and wears the pieces cut for it. A people may be
//! kin of another, a skin on the same rig: it wears what is cut for that
//! one, each piece in a shape of the kin's own. Everything a people may
//! have carries the number a store keeps it by, its own for good.

/// A material's colour by the name its glTF gives the material, linear RGB.
pub type Colours = &'static [(&'static str, [f32; 3])];

/// A colouring of some of a body's materials, by the names its glTF gives
/// them.
#[derive(Debug)]
pub struct Tint {
    pub id: u8,
    pub colours: Colours,
}

/// How far each morph target stands for something of a look, by the
/// target's name, on a body and on every piece it wears alike.
pub type Targets = &'static [(&'static str, f32)];

/// A face or a build: the body's own morph target it is, none the body as
/// it is modelled, and every target it stands.
#[derive(Debug)]
pub struct Shape {
    pub id: u8,
    pub morph: Option<&'static str>,
    pub targets: Targets,
}

/// What of a character a slider changes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Part {
    Face,
    Body,
}

/// A morph target of the body's moved by degrees, as far one way as the
/// other, and every target that goes with it, each so far at its end. It
/// moves skin and never a joint, so no clip and no grip knows of it.
#[derive(Debug)]
pub struct Slider {
    pub id: u8,
    pub part: Part,
    pub morph: &'static str,
    pub targets: Targets,
}

/// A people: `body`, the stem of its rig under `actors/`; `cut`, the body
/// its pieces are cut for, its own or the one it is kin of; `targets`, what
/// it stands whatever its look; and what one of it may have, `hair`,
/// `beards`, `tails` and `markings` by the names of their pieces of the kit,
/// going without always one more choice. A marking lies on the very skin,
/// and is cut for the people's own body.
#[derive(Debug)]
pub struct People {
    pub id: u8,
    pub name: &'static str,
    pub body: &'static str,
    pub cut: &'static str,
    pub targets: Targets,
    pub skins: &'static [Tint],
    pub irises: &'static [Tint],
    pub dyes: &'static [Tint],
    pub inks: &'static [Tint],
    pub faces: &'static [Shape],
    pub builds: &'static [Shape],
    pub sliders: &'static [Slider],
    pub hair: &'static [&'static str],
    pub beards: &'static [&'static str],
    pub tails: &'static [&'static str],
    pub markings: &'static [&'static str],
}

include!(concat!(env!("OUT_DIR"), "/looks.rs"));

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::{Kind, PIECES, SETS};

    /// A character is always of some people, and has one of everything it
    /// must have.
    #[test]
    fn every_people_is_whole() {
        assert!(!PEOPLES.is_empty());
        for people in PEOPLES {
            assert!(!people.skins.is_empty() && !people.irises.is_empty() && !people.dyes.is_empty() && !people.inks.is_empty(), "{}", people.name);
            assert!(!people.faces.is_empty() && !people.builds.is_empty(), "{}", people.name);
        }
        let mut bodies: Vec<&str> = PEOPLES.iter().map(|people| people.body).collect();
        bodies.sort();
        bodies.dedup();
        assert_eq!(bodies.len(), PEOPLES.len(), "a body is one people's");
    }

    /// A people's hair, beards, tails and markings are pieces of the kit,
    /// each of its kind and cut for its body or the one it wears the cuts of.
    #[test]
    fn a_peoples_hair_is_cut_for_it() {
        for people in PEOPLES {
            for (names, kind) in [(people.hair, Kind::Hair), (people.beards, Kind::Beard), (people.tails, Kind::Tail), (people.markings, Kind::Marking)] {
                for name in names {
                    let piece = PIECES.iter().find(|piece| piece.name == *name).unwrap_or_else(|| panic!("the kit has no `{name}`"));
                    assert_eq!(SETS[piece.set].kind, kind, "{name}");
                    assert!(piece.wearers.contains(&people.cut) || piece.wearers.contains(&people.body), "{name} is not cut for the {}", people.name);
                }
            }
        }
    }

    /// No target of a body is two things of its people's look: one would
    /// move with the other.
    #[test]
    fn each_target_is_one_thing() {
        for people in PEOPLES {
            let mut morphs: Vec<&str> = people.faces.iter().chain(people.builds).filter_map(|shape| shape.morph).chain(people.sliders.iter().map(|slider| slider.morph)).collect();
            let all = morphs.len();
            morphs.sort();
            morphs.dedup();
            assert_eq!(morphs.len(), all, "{}", people.name);
        }
    }
}
