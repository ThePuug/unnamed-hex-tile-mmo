//! A tile's cover: what stands in each of its seven slots. And what stands
//! over many tiles as seven of them say: the canopy the far ground is
//! coloured by, and the outcrop the far crags are stood from.

use serde::{Deserialize, Serialize};

use crate::{gathering::Material, Rock};

/// What stands in one slot of a tile. A tree stands in its site's first
/// slot and spans the second, which holds [`Content::Spanned`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Content {
    #[default]
    Empty,
    Brush,
    /// A stand of reeds in the shallows, which fibre is cut from.
    Reed,
    Pine,
    Deciduous,
    /// The second slot of the tree in the site's first.
    Spanned,
    Boulder,
    /// What a felled tree leaves in its first slot.
    PineStump,
    DeciduousStump,
    /// What lies on the ground for anyone to take: a pile of one
    /// material, whatever ground it lies on.
    Pile(Material),
    /// A piece lying on the ground for anyone to take: a bundle, whatever
    /// piece it holds, since a cover has no room to say which.
    Bundle,
    /// A slot what stands in the tile's centre fills.
    Filled,
    /// What players built (`crate::building`), each of its material,
    /// standing in the tile's centre and holding every slot.
    Hearth(Material),
    Blockade(Material),
    /// What a hub's settlers raise (`crate::building::Fixture`), each
    /// standing in the tile's centre: a tent, a wagon and a hitching
    /// post there alone, stakes and a storehouse holding every slot. A hitching post has
    /// its settler's horse tied at it, or stands empty while the horse
    /// is away with the wagon.
    Tent,
    Stakes,
    Wagon,
    Post,
    PostEmpty,
    Storehouse,
    /// A home on more tiles than one (`crate::building::Fixture`), in the
    /// centre of the first of them, turned the way the cover faces
    /// (`Cover::facing`).
    Pavilion,
    House,
    Tenement,
    /// A tile of a building that stands on a tile beside it: full, and
    /// drawn as nothing of its own.
    Annex,
    /// A tile of a building begun on a tile beside it and not yet raised:
    /// in no one's way, and no one else's to build on.
    AnnexBegun,
    /// A fixture begun and not yet raised, in the tile's centre, at a
    /// stage of `crate::building::STAGES` from 1: in no one's way, and
    /// the tile no one else's to build on.
    Raising(crate::building::Fixture, u8),
}

impl Content {
    /// How many of a tile's [`TILE_SLOTS`] it holds from its own on: a
    /// tree two, brush and a boulder one.
    pub fn slots(self) -> u8 {
        match self {
            Content::Empty | Content::Spanned | Content::Filled => 0,
            Content::Brush | Content::Reed | Content::Boulder | Content::PineStump | Content::DeciduousStump | Content::Wagon | Content::Raising(..) | Content::AnnexBegun => 1,
            Content::Hearth(_) | Content::Blockade(_) | Content::Stakes | Content::Storehouse | Content::Tent | Content::Post | Content::PostEmpty => TILE_SLOTS,
            Content::Pavilion | Content::House | Content::Tenement | Content::Annex => TILE_SLOTS,
            Content::Pile(_) | Content::Bundle => 1,
            Content::Pine | Content::Deciduous => 2,
        }
    }

    /// Whether the slot stands in a walker's way: a tree's two do, a
    /// boulder's and a stump's do, and every slot of a hearth, a
    /// blockade or stakes; brush's, a reed's and a pile's do not.
    pub fn is_solid(self) -> bool {
        !matches!(self, Content::Empty | Content::Brush | Content::Reed | Content::Raising(..) | Content::AnnexBegun) && !self.is_pile()
    }

    /// Whether it is a pile lying there, of a material or of a piece in a
    /// bundle, which anyone may open.
    pub fn is_pile(self) -> bool {
        matches!(self, Content::Pile(_) | Content::Bundle)
    }

    /// Whether it grows at a site: brush, reeds or a tree.
    pub fn is_growth(self) -> bool {
        matches!(self, Content::Brush | Content::Reed | Content::Pine | Content::Deciduous)
    }

    /// The bits a cover holds it as. A construct's are its kind's sixteen
    /// and its material's number in them.
    fn bits(self) -> u64 {
        match self {
            Content::Empty => 0,
            Content::Brush => 1,
            Content::Pine => 2,
            Content::Deciduous => 3,
            Content::Spanned => 4,
            Content::Boulder => 5,
            Content::PineStump => 6,
            Content::DeciduousStump => 7,
            Content::Pile(Material::Softwood) => 8,
            Content::Pile(Material::Hardwood) => 9,
            Content::Pile(Material::Sandstone) => 10,
            Content::Pile(Material::Limestone) => 11,
            Content::Pile(Material::Basement) => 12,
            Content::Pile(Material::Hide) => 15,
            Content::Reed => 16,
            Content::Pile(Material::Fibre) => 17,
            Content::Bundle => 18,
            Content::Filled => 13,
            Content::Hearth(of) => HEARTH_BITS | of.id() as u64,
            Content::Blockade(of) => BLOCKADE_BITS | of.id() as u64,
            Content::Tent => 96,
            Content::Stakes => 97,
            Content::Wagon => 98,
            Content::Post => 99,
            Content::PostEmpty => 100,
            Content::Storehouse => 101,
            Content::Raising(crate::building::Fixture::Tent, stage) => RAISING_BITS | stage as u64 & 3,
            Content::Raising(crate::building::Fixture::Stakes, stage) => RAISING_BITS + 4 | stage as u64 & 3,
            Content::Raising(crate::building::Fixture::Wagon, stage) => RAISING_BITS + 8 | stage as u64 & 3,
            Content::Raising(crate::building::Fixture::Post, stage) => RAISING_BITS + 12 | stage as u64 & 3,
            Content::Raising(crate::building::Fixture::Storehouse, stage) => RAISING_BITS + 16 | stage as u64 & 3,
            Content::Raising(crate::building::Fixture::Pavilion, stage) => RAISING_BITS + 20 | stage as u64 & 3,
            Content::Raising(crate::building::Fixture::House, stage) => RAISING_BITS + 24 | stage as u64 & 3,
            Content::Raising(crate::building::Fixture::Tenement, stage) => RAISING_BITS + 28 | stage as u64 & 3,
            Content::Pavilion => 140,
            Content::House => 141,
            Content::Tenement => 142,
            Content::Annex => 143,
            Content::AnnexBegun => 144,
        }
    }

    fn from_bits(bits: u64) -> Content {
        let bits = bits & CONTENT_MASK;
        let built = |content: fn(Material) -> Content| Material::kept_as((bits & 15) as u32).map_or(Content::Empty, content);
        match bits & !15 {
            HEARTH_BITS => return built(Content::Hearth),
            BLOCKADE_BITS => return built(Content::Blockade),
            _ => {}
        }
        match bits {
            1 => Content::Brush,
            2 => Content::Pine,
            3 => Content::Deciduous,
            4 => Content::Spanned,
            5 => Content::Boulder,
            6 => Content::PineStump,
            7 => Content::DeciduousStump,
            8 => Content::Pile(Material::Softwood),
            9 => Content::Pile(Material::Hardwood),
            10 => Content::Pile(Material::Sandstone),
            11 => Content::Pile(Material::Limestone),
            12 => Content::Pile(Material::Basement),
            13 => Content::Filled,
            15 => Content::Pile(Material::Hide),
            16 => Content::Reed,
            17 => Content::Pile(Material::Fibre),
            18 => Content::Bundle,
            96 => Content::Tent,
            97 => Content::Stakes,
            98 => Content::Wagon,
            99 => Content::Post,
            100 => Content::PostEmpty,
            101 => Content::Storehouse,
            105..=107 => Content::Raising(crate::building::Fixture::Tent, (bits & 3) as u8),
            109..=111 => Content::Raising(crate::building::Fixture::Stakes, (bits & 3) as u8),
            113..=115 => Content::Raising(crate::building::Fixture::Wagon, (bits & 3) as u8),
            117..=119 => Content::Raising(crate::building::Fixture::Post, (bits & 3) as u8),
            121..=123 => Content::Raising(crate::building::Fixture::Storehouse, (bits & 3) as u8),
            125..=127 => Content::Raising(crate::building::Fixture::Pavilion, (bits & 3) as u8),
            129..=131 => Content::Raising(crate::building::Fixture::House, (bits & 3) as u8),
            133..=135 => Content::Raising(crate::building::Fixture::Tenement, (bits & 3) as u8),
            140 => Content::Pavilion,
            141 => Content::House,
            142 => Content::Tenement,
            143 => Content::Annex,
            144 => Content::AnnexBegun,
            _ => Content::Empty,
        }
    }
}

/// The bits one slot's content takes in a [`Cover`].
const CONTENT_BITS: u32 = 8;
const CONTENT_MASK: u64 = (1 << CONTENT_BITS) - 1;

/// Where each kind of construct's contents begin, sixteen to a kind. A
/// store may hold 14 and the sixteens from 64 and from 80 for contents
/// no build has, so nothing new takes them.
const HEARTH_BITS: u64 = 32;
const BLOCKADE_BITS: u64 = 48;

/// Where a fixture being raised begins, four to a fixture: its stage in
/// the low two bits, from 1.
const RAISING_BITS: u64 = 104;

/// How many slots a tile has: its centre and one toward each neighbour.
/// What stands on the ground holds some of them, by its size.
pub const TILE_SLOTS: u8 = 7;

/// Where each slot lies: the centre, then toward each neighbour in turn
/// round the tile.
pub const SLOT_TOWARD: [(i32, i32); TILE_SLOTS as usize] = [(0, 0), (1, 0), (0, 1), (-1, 1), (-1, 0), (0, -1), (1, -1)];

/// Where each site lies: toward every other neighbour of a flat-top hex,
/// a third of a turn apart, so the centre stays free and three trunks
/// stand as far from each other as from the tile's edge.
pub const SITES: [(i32, i32); 3] = [(1, 0), (-1, 1), (0, -1)];

/// The slots each site's growth holds, in [`SLOT_TOWARD`] order: brush the
/// first, a tree both, the site's own and the next one round.
pub const SITE_SLOTS: [[usize; 2]; 3] = [[1, 2], [3, 4], [5, 6]];

/// How far from the centre toward the neighbour's centre a slot lies, as a
/// share of the centre spacing: the edge is at half, so this and the
/// sway together stay short of it and a tree stays on its tile.
pub const SLOT_SHARE: f64 = 0.32;

/// How far a tree stands off its slot, along the slot's direction and
/// across it, at most, as a share of the centre spacing.
pub const SLOT_JITTER: f64 = 0.10;

/// What makes one tree its own: hashed from its slot alone, so every
/// process draws the same tree and nothing of it crosses the wire.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sway {
    /// Its place off the slot, along the slot's direction and across it,
    /// as shares of the centre spacing within [`SLOT_JITTER`].
    pub along: f64,
    pub across: f64,
    /// Its turn about the vertical, in radians.
    pub yaw: f64,
    /// How far it has grown from a sapling toward its kind's full height,
    /// 0 to 1, most trees well along: the drawer sets the heights.
    pub growth: f64,
    /// Which of its kind's variations it is: a hash the drawer takes
    /// modulo the variations it has.
    pub variation: u32,
}

/// The sway of the tree in slot `k` of tile `(q, r)`.
pub fn sway(q: i32, r: i32, k: usize) -> Sway {
    let unit = |channel: u64| (mix(q, r, k, channel) >> 11) as f64 / (1u64 << 53) as f64;
    Sway {
        along: (2.0 * unit(1) - 1.0) * SLOT_JITTER,
        across: (2.0 * unit(2) - 1.0) * SLOT_JITTER,
        yaw: unit(3) * std::f64::consts::TAU,
        growth: unit(4).sqrt(),
        variation: (mix(q, r, k, 5) >> 32) as u32,
    }
}

/// The sway of the boulder in slot `k` of tile `(q, r)`, in
/// [`SLOT_TOWARD`] order: its own, apart from any site's.
pub fn boulder_sway(q: i32, r: i32, k: usize) -> Sway {
    sway(q, r, SITES.len() + k)
}

/// A sapling's height in world units, the least a tree stands: a player's.
pub const SAPLING_HEIGHT: f32 = 2.0;

/// A grown tree's height as a multiple of its model's: the model is built
/// to fit a tile, and the tree grows past it.
pub const GROWN: f32 = 2.5;

/// A tree model as modelgen builds it, one to a variation: its height, its
/// trunk's radius at the foot, and its stump's height, the stump being
/// that trunk's base. What the client draws a tree at and a walker keeps
/// clear of; a test holds the table to the models.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TreeForm {
    pub height: f32,
    pub trunk: f32,
    pub stump: f32,
}

/// The pine's variations, in the order its model holds them.
pub const PINE_FORMS: [TreeForm; 3] = [
    TreeForm { height: 5.5754, trunk: 0.17, stump: 0.4544 },
    TreeForm { height: 5.2143, trunk: 0.17, stump: 0.4315 },
    TreeForm { height: 5.8816, trunk: 0.17, stump: 0.4971 },
];

/// The deciduous tree's variations, in the order its model holds them.
pub const DECIDUOUS_FORMS: [TreeForm; 3] = [
    TreeForm { height: 3.6588, trunk: 0.28, stump: 0.6477 },
    TreeForm { height: 3.7533, trunk: 0.28, stump: 0.6297 },
    TreeForm { height: 3.7191, trunk: 0.28, stump: 0.6876 },
];

/// The form of the tree, or of the tree a stump was, that `content` names,
/// as its sway's `variation` picks it: none for anything else.
pub fn tree_form(content: Content, variation: u32) -> Option<TreeForm> {
    let forms: &[TreeForm] = match content {
        Content::Pine | Content::PineStump => &PINE_FORMS,
        Content::Deciduous | Content::DeciduousStump => &DECIDUOUS_FORMS,
        _ => return None,
    };
    Some(forms[variation as usize % forms.len()])
}

/// The scale a tree model `model_height` tall stands at, `growth` of the
/// way grown: from the sapling's height toward [`GROWN`] times its own.
pub fn tree_scale(model_height: f32, growth: f32) -> f32 {
    let full = model_height * GROWN;
    let height = SAPLING_HEIGHT + (full - SAPLING_HEIGHT).max(0.0) * growth.clamp(0.0, 1.0);
    height / model_height.max(1e-3)
}

/// The least a boulder stands, as a share of its model: a stone a player
/// steps over, on ground where the rock has only begun to show.
pub const BOULDER_SMALL: f32 = 0.4;

/// The most a boulder stands, as a share of its model: a block taller than
/// a player, where every slot is rock and the tile is a face.
pub const BOULDER_LARGE: f32 = 3.3;

/// The boulder model's half-width and height at its own scale, which the
/// client draws it at: what a walker keeps clear of, and steps over where
/// it stands lower than the walker's waist.
pub const BOULDER_RADIUS: f32 = 0.6;
pub const BOULDER_HEIGHT: f32 = 0.55;

/// How far the boulder in slot `k` of tile `(q, r)` has grown, 0 to 1: its
/// own growth as the rock round it crowds it, small where one shows
/// through the soil, full where every slot is rock.
pub fn boulder_growth(cover: Cover, q: i32, r: i32, k: usize) -> f32 {
    boulder_sway(q, r, k).growth as f32 * cover.boulders().count() as f32 / TILE_SLOTS as f32
}

/// The scale a boulder `growth` of the way grown stands at, from
/// [`BOULDER_SMALL`] of its model toward [`BOULDER_LARGE`].
pub fn boulder_scale(growth: f32) -> f32 {
    BOULDER_SMALL + (BOULDER_LARGE - BOULDER_SMALL) * growth.clamp(0.0, 1.0)
}

/// A draw in [0, 1) for slot `k` of tile `(q, r)`: what a far crag's
/// slots are filled by, against the share of rock its summary read.
pub fn boulder_draw(q: i32, r: i32, k: usize) -> f64 {
    (mix(q, r, SITES.len() + k, 6) >> 11) as f64 / (1u64 << 53) as f64
}

/// A hash of a slot and a channel: exact in the integers, so a tile a
/// million tiles out sways as one at the origin would.
fn mix(q: i32, r: i32, k: usize, channel: u64) -> u64 {
    let mut x = (q as u32 as u64) << 32 | (r as u32 as u64);
    x ^= (k as u64) << 3 ^ channel.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// What stands on a tile, in one `u64` so it crosses the wire as one:
/// each of the seven slots' [`Content`] in [`CONTENT_BITS`], slot `k` from
/// bit `k * CONTENT_BITS` in [`SLOT_TOWARD`] order; and the boulders' rock
/// in the two bits past those, read only where a boulder stands; and in
/// the four past those the way what is built on the tile faces, where it
/// faces any ([`FACINGS`]). The
/// server's store keeps a changed tile as these bits, so changing the
/// layout needs a migration of what it keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Cover(u64);

/// The first rock bit.
const ROCK_BIT: u32 = CONTENT_BITS * TILE_SLOTS as u32;

/// The first bit of the way what is built on a tile faces: none where
/// the four are 0, else one more than its place in [`FACINGS`].
const FACING_BIT: u32 = ROCK_BIT + 2;

/// The twelve ways a thing built on a tile may face, as steps over the
/// grid, a twelfth of a turn apart and in turn: toward each of the six
/// tiles beside it, and toward the corner between each two.
pub const FACINGS: [(i32, i32); 12] = [(1, 0), (2, -1), (1, -1), (1, -2), (0, -1), (-1, -1), (-1, 0), (-2, 1), (-1, 1), (-1, 2), (0, 1), (1, 1)];

impl Rock {
    /// The two bits a cover and an outcrop carry the rock as.
    fn to_bits(self) -> u64 {
        match self {
            Rock::Shale => 0,
            Rock::Sandstone => 1,
            Rock::Limestone => 2,
            Rock::Basement => 3,
        }
    }

    /// The rock two bits name; bits past them are ignored.
    fn from_bits(bits: u64) -> Rock {
        match bits & 3 {
            0 => Rock::Shale,
            1 => Rock::Sandstone,
            2 => Rock::Limestone,
            _ => Rock::Basement,
        }
    }
}

impl Cover {
    pub const NONE: Cover = Cover(0);

    /// The cover these bits hold: bits past the facing's are dropped, a
    /// slot's bits that name no content read as empty, and a facing that
    /// is none of [`FACINGS`] as none.
    pub fn from_bits(bits: u64) -> Cover {
        let facing = Some((bits >> FACING_BIT & 15) as usize).filter(|&place| place > 0).map(|place| place - 1).filter(|&toward| toward < FACINGS.len());
        (0..TILE_SLOTS as usize).fold(Cover(bits & (3 << ROCK_BIT)).faced(facing), |c, k| c.with_content(k, Content::from_bits(bits >> (k as u32 * CONTENT_BITS))))
    }

    /// Which of [`FACINGS`] what is built on the tile faces, by its place
    /// there; none where it faces no way.
    pub fn facing(self) -> Option<usize> {
        ((self.0 >> FACING_BIT & 15) as usize).checked_sub(1)
    }

    /// This cover with what is built on it facing `toward`, a place in
    /// [`FACINGS`], or no way.
    pub fn faced(self, toward: Option<usize>) -> Cover {
        debug_assert!(toward.is_none_or(|toward| toward < FACINGS.len()));
        Cover((self.0 & !(15 << FACING_BIT)) | toward.map_or(0, |toward| toward as u64 + 1) << FACING_BIT)
    }

    pub fn bits(self) -> u64 {
        self.0
    }

    /// What stands in slot `k`, in [`SLOT_TOWARD`] order.
    pub fn content(self, k: usize) -> Content {
        debug_assert!(k < TILE_SLOTS as usize);
        Content::from_bits(self.0 >> (k as u32 * CONTENT_BITS))
    }

    /// This cover with slot `k` holding `content`, and nothing else moved.
    pub(crate) fn with_content(self, k: usize, content: Content) -> Cover {
        debug_assert!(k < TILE_SLOTS as usize);
        let at = k as u32 * CONTENT_BITS;
        Cover((self.0 & !(CONTENT_MASK << at)) | content.bits() << at)
    }

    /// What grows at site `k`, in [`SITES`] order: brush, a tree, or
    /// nothing.
    pub fn growth(self, k: usize) -> Content {
        debug_assert!(k < SITES.len());
        Some(self.content(SITE_SLOTS[k][0])).filter(|c| c.is_growth()).unwrap_or_default()
    }

    /// This cover with `growth` at site `k`, holding the slots its size
    /// takes; the slots what grew there before held are freed.
    pub fn with(self, k: usize, growth: Content) -> Cover {
        debug_assert!(growth == Content::Empty || growth.is_growth());
        let [first, second] = SITE_SLOTS[k];
        let mut cover = self;
        if self.growth(k).slots() == 2 {
            cover = cover.with_content(second, Content::Empty);
        }
        cover = cover.with_content(first, growth);
        if growth.slots() == 2 {
            cover = cover.with_content(second, Content::Spanned);
        }
        cover
    }

    /// Whether a boulder stands in slot `k`, in [`SLOT_TOWARD`] order.
    pub fn boulder(self, k: usize) -> bool {
        self.content(k) == Content::Boulder
    }

    /// This cover with a boulder in slot `k`.
    pub fn with_boulder(self, k: usize) -> Cover {
        self.with_content(k, Content::Boulder)
    }

    /// This cover with no boulder in slot `k`; what else stands there
    /// stays.
    pub fn without_boulder(self, k: usize) -> Cover {
        if self.boulder(k) { self.with_content(k, Content::Empty) } else { self }
    }

    /// The slots boulders stand in.
    pub fn boulders(self) -> impl Iterator<Item = usize> {
        (0..TILE_SLOTS as usize).filter(move |&k| self.boulder(k))
    }

    /// The rock the boulders are.
    pub fn rock(self) -> Rock {
        Rock::from_bits(self.0 >> ROCK_BIT)
    }

    /// This cover with its boulders of `rock`.
    pub fn with_rock(self, rock: Rock) -> Cover {
        Cover((self.0 & !(3 << ROCK_BIT)) | rock.to_bits() << ROCK_BIT)
    }

    /// Whether `growth` may stand at site `k`: every slot it would hold is
    /// empty.
    pub fn has_room(self, k: usize, growth: Content) -> bool {
        SITE_SLOTS[k][..growth.slots() as usize].iter().all(|&s| self.content(s) == Content::Empty)
    }

    /// How many of the tile's [`TILE_SLOTS`] hold something solid, trees
    /// and boulders alike: what movement reads.
    pub fn fullness(self) -> u8 {
        (0..TILE_SLOTS as usize).filter(|&k| self.content(k).is_solid()).count() as u8
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The sites a felled tree left its stump at, each with the stump.
    pub fn stumps(self) -> impl Iterator<Item = (usize, Content)> {
        (0..SITES.len())
            .map(move |k| (k, self.content(SITE_SLOTS[k][0])))
            .filter(|(_, c)| matches!(c, Content::PineStump | Content::DeciduousStump))
    }

    /// The sites something grows at, each with what grows there.
    pub fn filled(self) -> impl Iterator<Item = (usize, Content)> {
        (0..SITES.len()).map(move |k| (k, self.growth(k))).filter(|(_, g)| *g != Content::Empty)
    }
}

/// What stands over one part of a summary's ground: the share of the
/// part's growth sites that pine, deciduous and brush hold, in steps of
/// [`CANOPY_WHOLE`], five bits each, the rest empty. A tile's three sites
/// read exactly; a part of many tiles rounds each share to the nearest
/// step. Two bytes on the wire, and the density and the kinds' parts fall
/// out of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Canopy(u16);

/// A part's whole ground, in the steps its shares are counted in: a
/// multiple of a tile's sites, so a tile's reading is exact.
pub const CANOPY_WHOLE: u16 = 10 * SITES.len() as u16;

impl Canopy {
    pub const NONE: Canopy = Canopy(0);

    /// The canopy of one tile's cover.
    pub fn of(cover: Cover) -> Canopy {
        Self::of_counts(Self::tally(cover), SITES.len() as u32)
    }

    /// The sites of one tile's cover holding pine, deciduous and brush,
    /// reeds counted as brush.
    pub fn tally(cover: Cover) -> [u32; 3] {
        let mut counts = [0u32; 3];
        for (_, growth) in cover.filled() {
            counts[Self::index(growth)] += 1;
        }
        counts
    }

    /// The canopy of a ground of `sites` growth sites holding `counts`
    /// pine, deciduous and brush, each share rounded to the nearest step.
    pub fn of_counts(counts: [u32; 3], sites: u32) -> Canopy {
        let share = |count: u32| ((2 * count * CANOPY_WHOLE as u32 + sites) / (2 * sites)).min(31) as u16;
        Canopy(share(counts[0]) | share(counts[1]) << 5 | share(counts[2]) << 10)
    }


    pub fn from_bits(bits: u16) -> Canopy {
        Canopy(bits & 0x7FFF)
    }

    pub fn bits(self) -> u16 {
        self.0
    }

    fn index(kind: Content) -> usize {
        match kind {
            Content::Pine => 0,
            Content::Deciduous => 1,
            Content::Brush | Content::Reed => 2,
            _ => unreachable!("only growth is counted"),
        }
    }

    /// The steps of the ground `kind` holds; the empty ones are the rest.
    pub fn share(self, kind: Content) -> u16 {
        match kind {
            Content::Empty => CANOPY_WHOLE.saturating_sub(self.filled()),
            kind => (self.0 >> (5 * Self::index(kind))) & 31,
        }
    }

    /// The steps of the ground holding anything. Rounding each kind's
    /// share apart can carry the sum a step past the whole.
    pub fn filled(self) -> u16 {
        self.share(Content::Pine) + self.share(Content::Deciduous) + self.share(Content::Brush)
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The share of the ground holding anything, 0 to 1.
    pub fn density(self) -> f64 {
        self.filled().min(CANOPY_WHOLE) as f64 / CANOPY_WHOLE as f64
    }
}

/// The rock over the tiles a summary covers, read from the
/// [`crate::summary::SAMPLES`] sample tiles' slots: how many of those
/// readings hold a boulder, six bits, and the rock of the first sample
/// that holds one, two. A crag is rare and small, so the count is what
/// says one stands here and the rock is its own. One byte on the wire.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Outcrop(u8);

/// The slot readings an outcrop is made of, and the most it can count.
pub const OUTCROP_READINGS: u8 = crate::summary::SAMPLES as u8 * TILE_SLOTS;

impl Outcrop {
    pub const NONE: Outcrop = Outcrop(0);

    /// The outcrop of the sample tiles' covers.
    pub fn of(covers: &[Cover]) -> Outcrop {
        debug_assert!(covers.len() <= crate::summary::SAMPLES);
        let count = covers.iter().map(|c| c.boulders().count() as u8).sum::<u8>();
        match covers.iter().find(|c| c.boulders().next().is_some()) {
            Some(first) => Outcrop(count | (first.rock().to_bits() as u8) << 6),
            None => Outcrop::NONE,
        }
    }

    pub fn from_bits(bits: u8) -> Outcrop {
        Outcrop(bits)
    }

    pub fn bits(self) -> u8 {
        self.0
    }

    /// How many readings hold a boulder.
    pub fn boulders(self) -> u8 {
        self.0 & 63
    }

    /// The rock the boulders are.
    pub fn rock(self) -> Rock {
        Rock::from_bits((self.0 >> 6) as u64)
    }

    pub fn is_empty(self) -> bool {
        self.boulders() == 0
    }

    /// The share of the readings holding a boulder, 0 to 1.
    pub fn density(self) -> f64 {
        self.boulders() as f64 / OUTCROP_READINGS as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cover keeps the way it faces through its bits and through a
    /// change of what stands on it, and bits naming no way face none.
    #[test]
    fn a_facing_is_kept_with_the_cover() {
        assert_eq!(Cover::NONE.facing(), None);
        for toward in 0..FACINGS.len() {
            let faced = Cover::NONE.with_content(0, Content::Stakes).faced(Some(toward));
            assert_eq!((faced.facing(), faced.content(0)), (Some(toward), Content::Stakes));
            assert_eq!(Cover::from_bits(faced.bits()), faced);
            assert_eq!(faced.with_content(0, Content::Empty).facing(), Some(toward));
            assert_eq!(faced.faced(None), Cover::NONE.with_content(0, Content::Stakes));
        }
        assert_eq!(Cover::from_bits(13 << FACING_BIT).facing(), None);
        // In turn, a twelfth apart: each next is a step round from the last
        for (k, &(q, r)) in FACINGS.iter().enumerate() {
            let (nq, nr) = FACINGS[(k + 1) % FACINGS.len()];
            assert!((q * nr - r * nq) < 0, "{k} turns the same way round as the rest");
        }
    }

    #[test]
    fn slots_pack_and_unpack() {
        let c = Cover::NONE.with(0, Content::Pine).with(2, Content::Deciduous);
        assert_eq!(c.growth(0), Content::Pine);
        assert_eq!(c.growth(1), Content::Empty);
        assert_eq!(c.growth(2), Content::Deciduous);
        assert_eq!(Cover::from_bits(c.bits()), c);
        assert_eq!(c.filled().count(), 2);
        let [first, second] = SITE_SLOTS[0];
        assert_eq!((c.content(first), c.content(second)), (Content::Pine, Content::Spanned));
        let cut = c.with(0, Content::Brush);
        assert_eq!((cut.content(first), cut.content(second)), (Content::Brush, Content::Empty), "brush frees the tree's second slot");
    }

    /// A sway is the slot's alone: the same twice, different for each
    /// slot of a tile, and within its bounds.
    #[test]
    fn sway_is_the_slots_own_and_bounded() {
        assert_eq!(sway(5, -7, 2), sway(5, -7, 2));
        let sways: Vec<Sway> = (0..SITES.len()).map(|k| sway(5, -7, k)).collect();
        for (i, a) in sways.iter().enumerate() {
            assert!(a.along.abs() <= SLOT_JITTER && a.across.abs() <= SLOT_JITTER);
            assert!((0.0..=1.0).contains(&a.growth));
            assert!(a.yaw >= 0.0 && a.yaw < std::f64::consts::TAU);
            for b in &sways[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert_ne!(sway(1_000_000, -2_000_000, 0), sway(1_000_000, -2_000_000, 1));
    }

    /// A boulder holds one slot and stands in the way, whatever its rock;
    /// growth does not stand where one does.
    #[test]
    fn boulders_fill_their_slots() {
        let c = Cover::NONE.with_boulder(0).with_boulder(4).with_rock(Rock::Limestone);
        assert_eq!(c.boulders().collect::<Vec<_>>(), vec![0, 4]);
        assert_eq!(c.rock(), Rock::Limestone);
        assert_eq!(c.fullness(), 2);
        assert_eq!(Cover::from_bits(c.bits()), c);
        for rock in [Rock::Shale, Rock::Sandstone, Rock::Limestone, Rock::Basement] {
            assert_eq!(c.with_rock(rock).rock(), rock);
        }
        assert!(c.has_room(0, Content::Pine) && !c.has_room(1, Content::Pine) && c.has_room(1, Content::Brush));
        assert_eq!(c.with(0, Content::Pine).fullness(), 4, "a tree beside two boulders closes a tile");
        let all = (0..TILE_SLOTS as usize).fold(Cover::NONE, |c, k| c.with_boulder(k)).with_rock(Rock::Basement);
        assert_eq!(all.fullness(), TILE_SLOTS);
        assert_eq!(Cover::from_bits(u64::MAX).rock(), Rock::Basement);
        assert!((0..TILE_SLOTS as usize).all(|k| Cover::from_bits(u64::MAX).content(k) == Content::Empty), "bits naming no content read as empty");
    }

    /// An outcrop counts its covers' boulders and keeps their rock: none
    /// from none, every reading from covers all rock.
    #[test]
    fn an_outcrop_counts_the_boulders_its_covers_hold() {
        let samples = crate::summary::SAMPLES;
        assert!(Outcrop::of(&vec![Cover::NONE; samples]).is_empty());
        let face = (0..TILE_SLOTS as usize).fold(Cover::NONE, |c, k| c.with_boulder(k)).with_rock(Rock::Sandstone);
        let all = Outcrop::of(&vec![face; samples]);
        assert_eq!(all.boulders(), OUTCROP_READINGS);
        assert_eq!(all.rock(), Rock::Sandstone);
        assert_eq!(all.density(), 1.0);
        assert_eq!(Outcrop::from_bits(all.bits()), all);
        let one = Outcrop::of(&[Cover::NONE.with(0, Content::Pine), Cover::NONE.with_boulder(3).with_rock(Rock::Basement)]);
        assert_eq!((one.boulders(), one.rock()), (1, Rock::Basement));
    }

    /// Every site's slots are ring slots, each held by one site only.
    #[test]
    fn sites_hold_their_own_slots() {
        let mut seen = [false; TILE_SLOTS as usize];
        for (k, slots) in SITE_SLOTS.iter().enumerate() {
            assert_eq!(SLOT_TOWARD[slots[0]], SITES[k]);
            for &s in slots {
                assert!(s != 0 && !seen[s]);
                seen[s] = true;
            }
        }
    }

    /// A tree holds two slots and stands in the way; brush holds one and
    /// does not, so fullness counts only the trees' slots.
    #[test]
    fn fullness_counts_the_solid_slots() {
        let brush = (0..SITES.len()).fold(Cover::NONE, |c, k| c.with(k, Content::Brush));
        assert_eq!(brush.fullness(), 0);
        assert!(SITE_SLOTS.iter().all(|&[_, second]| brush.content(second) == Content::Empty), "brush holds one slot");
        assert_eq!(Cover::NONE.with(1, Content::Pine).fullness(), 2);
        assert_eq!(brush.with(0, Content::Pine).with(2, Content::Deciduous).fullness(), 4);
        let trees = (0..SITES.len()).fold(Cover::NONE, |c, k| c.with(k, Content::Pine));
        assert!(trees.fullness() <= TILE_SLOTS);
    }

    /// A tile's canopy is its sites exactly: none from none, the whole
    /// from a full one, a third a site from a mixture.
    #[test]
    fn a_tile_canopy_is_its_sites() {
        assert_eq!(Canopy::of(Cover::NONE), Canopy::NONE);
        let all = |kind: Content| Cover::NONE.with(0, kind).with(1, kind).with(2, kind);
        let pines = Canopy::of(all(Content::Pine));
        assert_eq!(pines.share(Content::Pine), CANOPY_WHOLE);
        assert_eq!(pines.share(Content::Empty), 0);
        assert_eq!(pines.density(), 1.0);
        assert_eq!(Canopy::from_bits(pines.bits()), pines);
        let mixed = Canopy::of(Cover::NONE.with(0, Content::Deciduous).with(1, Content::Brush));
        let third = CANOPY_WHOLE / 3;
        assert_eq!((mixed.share(Content::Pine), mixed.share(Content::Deciduous), mixed.share(Content::Brush)), (0, third, third));
        assert_eq!(mixed.share(Content::Empty), third);
    }

    /// A part of many tiles rounds each kind's share to the nearest step:
    /// a third of its sites is a tile's one site, a tree short of that is
    /// under half a step, and forty short is not.
    #[test]
    fn a_part_rounds_to_the_nearest_step() {
        let tile = Canopy::of(Cover::NONE.with(0, Content::Pine).with(1, Content::Brush));
        let sites = 81 * SITES.len() as u32;
        assert_eq!(Canopy::of_counts([81, 0, 81], sites), tile);
        assert_eq!(Canopy::of_counts([80, 0, 81], sites), tile, "one tree of 243 sites is under half a step");
        let cleared = Canopy::of_counts([41, 0, 81], sites);
        assert!(cleared.share(Content::Pine) < tile.share(Content::Pine));
        assert_eq!(cleared.share(Content::Brush), tile.share(Content::Brush));
    }
}
