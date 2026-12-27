//! Where the haven stands.

use bevy::prelude::Resource;
use qrz::Qrz;

/// Haven location, in hex coordinates.
///
/// A landing of an island: land clear of the sea, level to within a step
/// for some tiles about, with nothing hollow under it, and with trees and a crag
/// near: a hub is begun with wood and stone, and not every biome has both. That is
/// what the world's seed draws there and no rule of the world's, so the server's
/// `the_haven_stands_on_broad_level_land` and `a_hub_can_be_begun_at_the_haven`
/// hold the place to it. The z is
/// a placeholder — the server resolves the real one from the terrain at
/// startup, because elevation is generated, not authored.
pub const HAVEN_LOCATION: Qrz = Qrz { q: -677, r: 9986, z: 0 };

/// The haven a process is launched with: `HAVEN=<q>,<r>`, else
/// [`HAVEN_LOCATION`]. The server stands its spawn and its dens' difficulty
/// there, and the world viewer centres there, so one setting moves both to
/// another island.
pub fn launch() -> Qrz {
    let Ok(spec) = std::env::var("HAVEN") else { return HAVEN_LOCATION };
    let (q, r) = spec.split_once(',').expect("HAVEN is <q>,<r>");
    Qrz { q: q.trim().parse().expect("HAVEN's q is a whole number"), r: r.trim().parse().expect("HAVEN's r is a whole number"), z: 0 }
}

/// Where the haven stands in the world a client is in, as the server said
/// in `Event::Init`.
#[derive(Resource, Clone, Copy, Debug)]
pub struct Haven(pub Qrz);

impl Default for Haven {
    fn default() -> Self {
        Haven(HAVEN_LOCATION)
    }
}
