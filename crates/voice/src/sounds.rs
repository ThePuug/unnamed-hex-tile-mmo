//! The sounds tongues are made of, each by how a mouth makes it. Their
//! resonances are a grown human's; a voice scales them by its own head.

/// How the breath gets out while a sound is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Manner {
    Vowel,
    /// Through the mouth, open but narrow: w, y, l.
    Glide,
    /// The tongue struck shut by the breath, over and over or once.
    Trill,
    Tap,
    /// Through the nose.
    Nasal,
    /// Shut, then let go.
    Stop,
    /// Through a gap it hisses in.
    Hiss,
    /// Shut, then let go into a hiss.
    Burst,
    /// Through an open throat that does not sound.
    Breath,
}

/// A band of the noise a sound makes: its middle, its width, both Hz, and
/// how strong it is among the sound's others. A middle of 0 is wherever the
/// sound's second resonance stands.
pub type Band = (f32, f32, f32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sound {
    pub letters: &'static str,
    pub manner: Manner,
    /// The throat sounds through it.
    pub voiced: bool,
    /// How long it is unhurried and unstressed.
    pub seconds: f32,
    /// The mouth's first three resonances, Hz.
    pub mouth: [f32; 3],
    /// How far the mouth is already the next vowel's: 0 not at all, 1
    /// wholly. A vowel's is not read.
    pub yields: f32,
    pub noise: &'static [Band],
    /// The noise against a vowel, linear.
    pub loud: f32,
}

const fn vowel(letters: &'static str, seconds: f32, mouth: [f32; 3]) -> Sound {
    Sound { letters, manner: Manner::Vowel, voiced: true, seconds, mouth, yields: 0.0, noise: &[], loud: 0.0 }
}

const fn open(letters: &'static str, manner: Manner, seconds: f32, mouth: [f32; 3], yields: f32) -> Sound {
    Sound { letters, manner, voiced: true, seconds, mouth, yields, noise: &[], loud: 0.0 }
}

const fn noisy(letters: &'static str, manner: Manner, voiced: bool, seconds: f32, mouth: [f32; 3], yields: f32, noise: &'static [Band], loud: f32) -> Sound {
    Sound { letters, manner, voiced, seconds, mouth, yields, noise, loud }
}

pub const A: Sound = vowel("a", 0.105, [760.0, 1300.0, 2550.0]);
pub const AE: Sound = vowel("ae", 0.110, [680.0, 1750.0, 2500.0]);
pub const E: Sound = vowel("e", 0.095, [470.0, 1950.0, 2650.0]);
pub const I: Sound = vowel("i", 0.085, [300.0, 2250.0, 2950.0]);
pub const O: Sound = vowel("o", 0.100, [490.0, 900.0, 2500.0]);
pub const U: Sound = vowel("u", 0.090, [330.0, 780.0, 2350.0]);
pub const UH: Sound = vowel("ă", 0.075, [520.0, 1400.0, 2500.0]);
pub const AA: Sound = vowel("aa", 0.170, A.mouth);
pub const OO: Sound = vowel("oo", 0.190, U.mouth);
pub const OH: Sound = vowel("oh", 0.180, O.mouth);

pub const W: Sound = open("w", Manner::Glide, 0.065, [310.0, 680.0, 2250.0], 0.15);
pub const Y: Sound = open("y", Manner::Glide, 0.060, [280.0, 2250.0, 3000.0], 0.10);
pub const L: Sound = open("l", Manner::Glide, 0.060, [370.0, 1200.0, 2700.0], 0.30);
pub const R: Sound = open("r", Manner::Tap, 0.040, [430.0, 1400.0, 2100.0], 0.40);
pub const RR: Sound = open("rr", Manner::Trill, 0.120, [450.0, 1300.0, 2000.0], 0.35);
/// A purr: a trill held.
pub const PURR: Sound = open("rrr", Manner::Trill, 0.210, [430.0, 1250.0, 2000.0], 0.45);
pub const M: Sound = open("m", Manner::Nasal, 0.070, [270.0, 1000.0, 2200.0], 0.55);
pub const N: Sound = open("n", Manner::Nasal, 0.060, [270.0, 1700.0, 2600.0], 0.40);
pub const NY: Sound = open("ny", Manner::Nasal, 0.075, [270.0, 2150.0, 2950.0], 0.20);
pub const NG: Sound = open("ng", Manner::Nasal, 0.075, [270.0, 2000.0, 2500.0], 0.75);

/// A w and an m from a slow mouth. Lips that part quickly before a deep
/// round vowel are heard as a b.
pub const SLOW_W: Sound = Sound { seconds: 0.110, ..W };
pub const SLOW_M: Sound = Sound { seconds: 0.115, ..M };

const LIPS: &[Band] = &[(900.0, 1400.0, 1.0), (3000.0, 4000.0, 0.3)];
const TEETH: &[Band] = &[(4200.0, 2400.0, 1.0), (7000.0, 4000.0, 0.6)];
const BACK: &[Band] = &[(0.0, 500.0, 1.0), (4000.0, 2500.0, 0.25)];
const SS: &[Band] = &[(6300.0, 2200.0, 1.0), (8800.0, 3000.0, 0.6)];
const SHH: &[Band] = &[(2900.0, 900.0, 1.0), (4700.0, 2000.0, 0.7)];
const FF: &[Band] = &[(1600.0, 2200.0, 0.5), (7500.0, 7000.0, 1.0)];

const AT_LIPS: [f32; 3] = [260.0, 850.0, 2300.0];
const AT_TEETH: [f32; 3] = [270.0, 1750.0, 2700.0];
const AT_BACK: [f32; 3] = [270.0, 1900.0, 2350.0];
const AT_RIDGE: [f32; 3] = [290.0, 1950.0, 2550.0];

pub const P: Sound = noisy("p", Manner::Stop, false, 0.090, AT_LIPS, 0.60, LIPS, 0.22);
pub const B: Sound = noisy("b", Manner::Stop, true, 0.070, AT_LIPS, 0.60, LIPS, 0.12);
pub const T: Sound = noisy("t", Manner::Stop, false, 0.085, AT_TEETH, 0.45, TEETH, 0.30);
pub const D: Sound = noisy("d", Manner::Stop, true, 0.060, AT_TEETH, 0.45, TEETH, 0.14);
pub const K: Sound = noisy("k", Manner::Stop, false, 0.095, AT_BACK, 0.80, BACK, 0.34);
pub const G: Sound = noisy("g", Manner::Stop, true, 0.070, AT_BACK, 0.80, BACK, 0.17);

pub const S: Sound = noisy("s", Manner::Hiss, false, 0.095, AT_TEETH, 0.45, SS, 0.27);
pub const Z: Sound = noisy("z", Manner::Hiss, true, 0.070, AT_TEETH, 0.45, SS, 0.13);
pub const SH: Sound = noisy("sh", Manner::Hiss, false, 0.100, AT_RIDGE, 0.35, SHH, 0.30);
pub const ZH: Sound = noisy("zh", Manner::Hiss, true, 0.075, AT_RIDGE, 0.35, SHH, 0.15);
pub const F: Sound = noisy("f", Manner::Hiss, false, 0.090, AT_LIPS, 0.60, FF, 0.11);
pub const V: Sound = noisy("v", Manner::Hiss, true, 0.060, AT_LIPS, 0.60, FF, 0.04);
pub const KH: Sound = noisy("kh", Manner::Hiss, false, 0.090, AT_BACK, 0.80, BACK, 0.20);
pub const TS: Sound = noisy("ts", Manner::Burst, false, 0.120, AT_TEETH, 0.45, SS, 0.28);
pub const CH: Sound = noisy("ch", Manner::Burst, false, 0.120, AT_RIDGE, 0.35, SHH, 0.30);

/// A cat's spit.
pub const SPIT: Sound = noisy("khh", Manner::Hiss, false, 0.240, AT_BACK, 0.30, &[(3400.0, 3200.0, 1.0), (7200.0, 4000.0, 0.8)], 0.45);

pub const H: Sound = noisy("h", Manner::Breath, false, 0.065, [520.0, 1400.0, 2500.0], 1.0, &[], 0.0);
/// A w blown and not sung.
pub const WH: Sound = noisy("hw", Manner::Breath, false, 0.090, W.mouth, 0.25, &[], 0.0);
