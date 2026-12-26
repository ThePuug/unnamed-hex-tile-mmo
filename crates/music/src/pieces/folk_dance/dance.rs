//! The horo as a village dances it. The tune is in front, and what a
//! listener follows is who has it (`Turn`): one player alone, one asking
//! and another answering, two in unison, two in thirds, the lead's own turn
//! over a vamp. The band goes with that and never ahead of it: the bass and
//! the tambura's step, one tapan under it, its switch running more the more
//! play, an accordion holding the chords. No brass, no engine, no layer
//! that joins because it is time to.
//!
//! What it is to make a listener feel is joy, and a dance gives it by
//! holding back what everyone knows is coming. A tune heard twice through
//! is owed its close; now and then the answer does not come home, four bars
//! are put in on chords that want to go there (`Hold`), and only then does
//! everyone land on the tune together. What builds in between is the groove
//! and the harmony, and hardly the level: the more tension, the more strokes
//! to a bar in every hand and the more notes to the tune, and a figure that
//! comes again comes on other chords, one a bar and further out, where a
//! player alone has only home under them. How the tension goes through a play, how often it
//! is held back and in which way, is the seed's (`Manner`), and every part
//! reads it from one place (`Form::tension`).

use super::{at_degree, liked, nearest_tonic, vel, Bones, LASTS_S, ROOM_S, TUNE};
use crate::band::{instrument, Part};
use crate::pieces::Params;
use crate::rng::Rng;
use crate::score::{Instrument, Note, Role, Score, Section, TICKS_PER_EIGHTH as E};
use crate::solo;
use crate::tension::{Reach, JOY};
use crate::theory::melody::{self, run_between, Theme, Tone};
use crate::theory::phrase;
use crate::theory::schema::{rows, Schema, HORO, HORO_ALONE, HORO_HELD};
use crate::theory::{Chord, Meter, Mode};
use crate::tune::{self, Placed, Tune};
use crate::variation::{self, Role as Bar};

/// General MIDI programs, 0-based.
const ACCORDION: u8 = 21;
const STEEL_GUITAR: u8 = 25;
const FINGER_BASS: u8 = 33;
const TENOR_SAX: u8 = 66;
const FIDDLE: u8 = 110;
const CLARINET: u8 = 71;
/// The kit the tapan is played on, and its keys: the big soft stick on the
/// bass drum, the thin switch on the side stick.
const KIT: u8 = 0;
const BEATER: u8 = 35;
const SWITCH: u8 = 37;

const CH_BASS: u8 = 0;
const CH_FIGURE: u8 = 1;
const CH_LEAD: u8 = 2;
const CH_SECOND: u8 = 4;
const CH_CHORDS: u8 = 6;
const CH_DOUBLE: u8 = 7;
const CH_KIT: u8 = 9;

/// Who may take the tune from the lead, or a third under it.
const SECONDS: [u8; 3] = [FIDDLE, ACCORDION, CLARINET];

/// The stretch of the dance's tempo under the fight's.
const DANCED: (f32, f32) = (0.0, 2.0 / 3.0);

const BARS: u32 = phrase::BARS;
/// The bars of the taksim.
const TAKSIM_BARS: u32 = 2;

/// The bars the last stroke rings after it lands.
const RING_BARS: u32 = 2;

/// The tune a third up, where it lands after being held back.
const CLIMB: i32 = 2;

/// What a phrase pair of the dance plays: a kolyano, or the lead's own
/// turn over the vamp.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pair {
    Kolyano(usize),
    Solo,
}

/// How a play's tension goes from end to end, which the seed draws first of
/// all that is not the dance's bones.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Manner {
    /// Round after round, each let down about as far as the last.
    Rounds,
    /// From one player to all of it, let down less each time.
    Climb,
    /// Held back again and again.
    Teasing,
    /// Up, down to one player and hardly a drum, and up again.
    Breather,
}

const MANNERS: [Manner; 4] = [Manner::Rounds, Manner::Climb, Manner::Teasing, Manner::Breather];

impl Manner {
    fn name(self) -> &'static str {
        match self {
            Manner::Rounds => "rounds",
            Manner::Climb => "one long climb",
            Manner::Teasing => "teasing",
            Manner::Breather => "breather",
        }
    }

    /// How likely a pair's answer is held back, for every pair since one
    /// was.
    fn holds(self) -> f32 {
        match self {
            Manner::Rounds => 0.2,
            Manner::Climb => 0.12,
            Manner::Teasing => 0.35,
            Manner::Breather => 0.16,
        }
    }

    /// The tension a lone player starts from `x` of the way through.
    fn floor(self, x: f32) -> f32 {
        match self {
            Manner::Rounds => 0.15,
            Manner::Climb => 0.05 + 0.4 * x,
            Manner::Teasing => 0.2,
            Manner::Breather => 0.1 + 0.2 * x,
        }
    }
}

/// How an answer is held back.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hold {
    /// The band stops on the chord and the tapan rolls under one long cry.
    Roll,
    /// The tune's first bar over and over, higher each time, the band
    /// striking the downbeats alone.
    Climb,
    /// Everyone regroups in threes across the bar, one figure stepping up a
    /// group at a time, as wedding bands do where a section ends.
    Threes,
    /// It dies down to nothing.
    Stop,
}

const HOLDS: [Hold; 4] = [Hold::Roll, Hold::Climb, Hold::Threes, Hold::Stop];

/// Who has the tune through a phrase.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Turn {
    Alone,
    /// The second asks and the lead answers.
    Handed,
    Unison,
    Thirds,
    Solo,
    Held(Hold),
}

/// Whose turn a kolyano's telling may be, in the order its weights go.
const TURNS: [Turn; 4] = [Turn::Alone, Turn::Handed, Turn::Unison, Turn::Thirds];

impl Turn {
    fn name(self) -> &'static str {
        match self {
            Turn::Alone => "one alone",
            Turn::Handed => "asked and answered",
            Turn::Unison => "in unison",
            Turn::Thirds => "in thirds",
            Turn::Solo => "the lead's turn",
            Turn::Held(Hold::Roll) => "held on a roll",
            Turn::Held(Hold::Climb) => "held, climbing",
            Turn::Held(Hold::Threes) => "held in threes",
            Turn::Held(Hold::Stop) => "held, dying down",
        }
    }
}

/// Four bars of the dance.
struct Phrase {
    pair: Pair,
    turn: Turn,
    /// Whether it is its pair's question.
    asks: bool,
    /// Whether its row comes home.
    closed: bool,
    /// Its tension at its first bar line and at its last, 0 to 1.
    tension: (f32, f32),
    /// Degrees the tune is said up by.
    up: i32,
    /// Whether the tune is sung, held tone to tone, or played detached.
    sung: bool,
    /// Whether the band stops for its last bar and leaves the tune alone
    /// with its close.
    stops: bool,
    /// Whether it is harmonised as a figure is when it comes again.
    again: bool,
    /// What it hangs on, where the answer is held back.
    hangs: Option<&'static Schema>,
}

/// How the dance opens, as the dances surveyed open: most straight in,
/// the band together from its first stroke; some after a solo in free
/// time over a held chord, the taksim; the tapan alone for a bar is the
/// tradition's least written down, kept the least drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Opening {
    Straight,
    Taksim,
    Tapan,
}

const OPENINGS: [Opening; 3] = [Opening::Straight, Opening::Taksim, Opening::Tapan];

impl Opening {
    fn name(self) -> &'static str {
        match self {
            Opening::Straight => "straight in",
            Opening::Taksim => "a taksim",
            Opening::Tapan => "the tapan",
        }
    }
}

/// How the tempo moves, a phrase pair at a time and never smoothly, so
/// the meter holds: most often not at all, as Bulgarian dance records hold
/// theirs; else — the shapes a horo's tempo is written down taking:
/// pressing on through the last quarter, as a band pushes its dancers; a
/// step faster at every new section; building from the first pair to the
/// last; or faster to past the middle and back, giving the dancers a rest.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pace {
    Steady,
    Press,
    Steps,
    Build,
    Arch,
}

const PACES: [Pace; 5] = [Pace::Steady, Pace::Press, Pace::Steps, Pace::Build, Pace::Arch];

impl Pace {
    fn name(self) -> &'static str {
        match self {
            Pace::Steady => "one tempo",
            Pace::Press => "pressing on",
            Pace::Steps => "a step a section",
            Pace::Build => "building",
            Pace::Arch => "up and back",
        }
    }
}

/// How the dance ends, as the dances surveyed end: most stop on the
/// cadence of a section the listener knows — the first come back, or the
/// last played twice — the band striking the tonic once on the downbeat
/// after it; some play the last four bars three times before that stroke;
/// some hold the last tone; the unison run into a hit is a concert's
/// showpiece, seldom a dance's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ending {
    Stop,
    Tag,
    Held,
    Run,
}

const ENDINGS: [Ending; 4] = [Ending::Stop, Ending::Tag, Ending::Held, Ending::Run];

impl Ending {
    fn name(self) -> &'static str {
        match self {
            Ending::Stop => "a stop",
            Ending::Tag => "the last line three times",
            Ending::Held => "a held tone",
            Ending::Run => "a unison run",
        }
    }
}

struct Form {
    bones: Bones,
    phrases: Vec<Phrase>,
    tune: Tune,
    pace: Pace,
    ending: Ending,
    /// Whether the accordion holds its chords or squeezes them off the beat
    /// where the band is full.
    squeezes: bool,
    bar: u32,
    reach: Reach,
}

impl Form {
    fn bars(&self) -> u32 {
        self.phrases.len() as u32 * BARS
    }
    fn phrase(&self, bar: u32) -> &Phrase {
        &self.phrases[((bar / BARS) as usize).min(self.phrases.len() - 1)]
    }
    fn chord(&self, bar: u32) -> Chord {
        self.tune.chords[bar as usize]
    }
    /// The tension through `bar`, 0 to 1.
    fn tension(&self, bar: u32) -> f32 {
        let (a, z) = self.phrase(bar).tension;
        let x = if bar < self.bars() { ((bar % BARS) as f32 + 0.5) / BARS as f32 } else { 1.0 };
        a + (z - a) * x
    }
    /// How `bar`'s answer is held back, where it is.
    fn held(&self, bar: u32) -> Option<Hold> {
        match self.phrase(bar).turn {
            Turn::Held(h) => Some(h),
            _ => None,
        }
    }
}

/// What each phrase pair of a dance `pairs` long plays: each of `n`
/// kolena twice running, as many as fit twice; then the lead's turn over
/// the vamp where `solo` and there is room for it and a kolyano after; then
/// the round again from the second kolyano, as a band comes back round its
/// figures; the last pair the first kolyano where the dance `returns` to
/// it.
fn order(pairs: usize, n: usize, solo: bool, returns: bool) -> Vec<Pair> {
    let n = n.min((pairs / 2).max(1));
    let mut seq: Vec<Pair> = (0..n).flat_map(|k| [Pair::Kolyano(k); 2]).collect();
    let turn = if !solo { 0 } else if pairs >= seq.len() + 4 { 2 } else if pairs >= seq.len() + 2 { 1 } else { 0 };
    seq.extend(std::iter::repeat_n(Pair::Solo, turn));
    let mut k = 1 % n;
    while seq.len() < pairs {
        seq.extend([Pair::Kolyano(k); 2]);
        k = (k + 1) % n;
    }
    seq.truncate(pairs);
    if returns {
        *seq.last_mut().unwrap() = Pair::Kolyano(0);
    }
    seq
}

/// The dance's phrases: every pair of `order` with whose turn it is, its
/// tension, and the holds between. A figure new to the listener is likelier
/// one player's, one they have just heard the band's; no turn comes twice
/// running, so the tune is always being passed on. An answer is the
/// likelier held back the longer none has been, and the last pair is always
/// landed on out of a hold: that is what the dance was keeping.
fn plan(manner: Manner, order: &[Pair], mode: Mode, rng: &mut Rng) -> Vec<Phrase> {
    let last = order.len() - 1;
    let lull = (manner == Manner::Breather).then(|| (order.len() * rng.range(40, 65) as usize / 100).clamp(1, last.saturating_sub(1).max(1)));
    let mut phrases: Vec<Phrase> = Vec::new();
    let (mut since, mut before, mut kind): (usize, Option<Turn>, Option<Hold>) = (0, None, None);
    for (i, pair) in order.iter().enumerate() {
        let lands = phrases.last().is_some_and(|p| matches!(p.turn, Turn::Held(_)));
        let again = i > 0 && order[i - 1] == *pair;
        let turn = if *pair == Pair::Solo {
            Turn::Solo
        } else if lull == Some(i) {
            Turn::Alone
        } else {
            let mut weights = if lands || i == last {
                [0.0, 0.0, 1.0, 1.2]
            } else if i == 0 {
                [3.0, 0.8, 1.5, 0.5]
            } else if again {
                [0.4, 1.0, 2.0, 2.5]
            } else {
                [2.5, 2.0, 0.8, 0.5]
            };
            if let Some(k) = TURNS.iter().position(|t| Some(*t) == before) {
                weights[k] = 0.0;
            }
            TURNS[rng.weighted(&weights)]
        };
        let floor = manner.floor(i as f32 / last as f32) + 0.1 * rng.f32();
        let (a, z) = match turn {
            _ if lull == Some(i) => (0.0, 0.08),
            _ if lands => (1.0, 0.72 - 0.12 * rng.f32()),
            Turn::Alone => (floor, floor + 0.12),
            Turn::Handed => (floor + 0.14, floor + 0.3),
            Turn::Unison => (floor + 0.3, floor + 0.46),
            Turn::Thirds => (floor + 0.38, floor + 0.56),
            Turn::Solo if before == Some(Turn::Solo) => (floor + 0.4, 0.95),
            Turn::Solo => (floor + 0.05, floor + 0.4),
            Turn::Held(_) => unreachable!("a hold is no pair's turn"),
        };
        let (a, z) = (a.min(0.95 + lands as u8 as f32 * 0.05), z.min(0.95));
        // Everyone lands out of a hold, so none leads into the lead's turn.
        let running_on = order.get(i + 1) == Some(&Pair::Solo);
        let holds = i < last && !running_on && (i + 1 == last || (i > 0 && lull != Some(i + 1) && rng.chance((manner.holds() * since as f32).min(0.85))));
        let up = if lands && rng.chance(0.6) { CLIMB } else { 0 };
        let sung = match turn {
            Turn::Alone => rng.chance(0.85),
            Turn::Handed => rng.chance(0.3),
            _ => lands && rng.chance(0.4),
        };
        let stops = !holds && i < last && *pair != Pair::Solo && rng.chance(if manner == Manner::Teasing { 0.5 } else { 0.3 });
        let middle = (a + z) / 2.0;
        let again = lands || again && rng.chance(0.8);
        phrases.push(Phrase { pair: *pair, turn, asks: true, closed: false, tension: (a, middle), up, sung, stops: false, again, hangs: None });
        phrases.push(Phrase { pair: *pair, turn, asks: false, closed: !holds, tension: (middle, z), up, sung, stops, again, hangs: None });
        before = Some(turn);
        since += 1;
        if holds {
            let weights: [f32; 4] = std::array::from_fn(|k| if Some(HOLDS[k]) == kind { 0.0 } else { [2.5, 2.5, 3.0, 1.5][k] });
            let hold = HOLDS[rng.weighted(&weights)];
            let tension = if hold == Hold::Stop { (z * 0.6, 0.0) } else { (z, 1.0) };
            let hung = rows(&HORO_HELD, mode).0;
            let hangs = Some(hung[rng.below(hung.len())]);
            phrases.push(Phrase { pair: *pair, turn: Turn::Held(hold), asks: false, closed: false, tension, up: 0, sung: true, stops: false, again: false, hangs });
            (since, kind) = (0, Some(hold));
        }
    }
    phrases
}

/// The tune through `phrases` and the chords under it: a kolyano's theme on
/// its question and its answer, on other chords when it comes again, and on
/// hardly any under a player alone; under
/// the lead's turn the `vamp`; and where the answer is held back, what it
/// hangs on.
fn tuned(bones: &Bones, phrases: &[Phrase], vamp: &Schema, meter: &Meter) -> Tune {
    let (mut chords, mut bars, mut shifts) = (Vec::new(), Vec::new(), Vec::new());
    // The theme last told, which a hold takes its figure from.
    let mut told = &bones.kolena[0];
    for (i, p) in phrases.iter().enumerate() {
        if let Pair::Kolyano(k) = p.pair {
            told = &bones.kolena[k];
        }
        let row = match (p.hangs, p.turn) {
            (Some(hung), _) => hung,
            (None, Turn::Solo) => vamp,
            (None, Turn::Alone) => &HORO_ALONE[p.closed as usize],
            _ if p.again => told.again[p.closed as usize],
            _ => told.first[p.closed as usize],
        };
        let row_chords: Vec<Chord> = (0..BARS as usize).map(|k| row.chord(k, 3)).collect();
        match p.turn {
            Turn::Held(hold) => {
                let to = phrases.get(i + 1).map_or(0, |next| match next.pair {
                    Pair::Kolyano(k) => bones.kolena[k].theme.bars(meter)[0][0].degree + next.up,
                    Pair::Solo => 0,
                });
                bars.extend(hanging(hold, &told.theme, meter, row_chords[0], to));
            }
            _ => bars.extend(melody::phrase(&told.theme, meter, bones.form, tune::open_tone(row_chords[1]), if row.closed { 0 } else { tune::open_tone(row_chords[3]) })),
        }
        chords.extend(row_chords);
        shifts.extend([p.up; BARS as usize]);
    }
    Tune { chords, bars, shifts }
}

/// What the lead plays over `chord` while the answer is held back, its last
/// bar one tone, a rest, and a pickup stepping up to `to`, where the tune
/// lands.
fn hanging(hold: Hold, theme: &Theme, meter: &Meter, chord: Chord, to: i32) -> Vec<Vec<Tone>> {
    let eighths = meter.eighths();
    let strong = meter.strong_eighths();
    let (first, last) = (strong[1], *strong.last().unwrap());
    // The chord's highest tone within an octave of home.
    let high = chord.degrees().iter().map(|d| d.rem_euclid(7)).max().unwrap();
    let said = &theme.bars(meter)[0];
    let one = |len: u32, degree: i32| vec![Tone { onset: 0, len, degree }];
    let pickup = |from: i32| {
        let mut bar = one(first, from);
        bar.extend((last..eighths).map(|e| Tone { onset: e, len: 1, degree: to - (eighths - e) as i32 }));
        bar
    };
    match hold {
        Hold::Roll => {
            let turning = (0..eighths).map(|e| Tone { onset: e, len: 1, degree: high + !meter.strong(e) as i32 }).collect();
            vec![one(eighths, high), one(eighths, high), turning, pickup(high)]
        }
        Hold::Climb => vec![said.clone(), melody::sequence(said, 2), melody::sequence(said, 4), pickup(high)],
        Hold::Threes => {
            // A tone struck twice and the one under it, a group of three
            // stepping up on the last whatever the bar.
            let mut bars: Vec<Vec<Tone>> = (0..BARS - 1)
                .map(|b| {
                    let of = |e: u32| (b * eighths + e) as i32;
                    (0..eighths).map(|e| Tone { onset: e, len: 1, degree: (of(e) / 3 - 1).min(high + 2) + (of(e) % 3 < 2) as i32 }).collect()
                })
                .collect();
            bars.push(pickup(high));
            bars
        }
        Hold::Stop => vec![said.clone(), one(last, said.last().unwrap().degree), melody::sequence(said, -1), pickup(0)],
    }
}

pub fn build(params: &Params) -> Score {
    compose(params).0
}

/// The score, and the form it was written on.
fn compose(params: &Params) -> (Score, Form) {
    let rng = Rng::new(params.seed);
    let band = params.band;
    let bones = Bones::draw(params, &mut rng.fork(0));
    let mut skeleton = rng.fork(1);
    let tempo = bones.tempo(DANCED);
    let meter = bones.groove.meter();

    let manner = MANNERS[skeleton.weighted(&liked(params, [3.0, 2.0, 2.5, 2.0], MANNERS.map(Manner::name)))];
    let vamps: Vec<&Schema> = rows(&HORO, bones.key.mode).0.into_iter().filter(|s| s.roots[..2] == s.roots[2..]).collect();
    let vamp = vamps[skeleton.below(vamps.len())];
    let solo = skeleton.chance(0.6);
    let pairs = ((skeleton.range(LASTS_S.0, LASTS_S.1) as f32 / (2.0 * bones.phrase_s(tempo))).round() as usize).clamp(6, 16);
    let order = order(pairs, bones.kolena.len(), solo, skeleton.chance(0.6));
    let phrases = plan(manner, &order, bones.key.mode, &mut skeleton);
    let tune = tuned(&bones, &phrases, vamp, &meter);

    let opening = OPENINGS[skeleton.weighted(&liked(params, [3.0, 2.0, 1.0], OPENINGS.map(Opening::name)))];
    // Bulgarian dance records hold one tempo, fifteen in seventeen; the
    // rest press on, most from about halfway.
    let pace = PACES[skeleton.weighted(&liked(params, [15.0, 1.0, 1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0], PACES.map(Pace::name)))];
    let ending = ENDINGS[skeleton.weighted(&liked(params, [11.0, 3.0, 3.0, 2.0], ENDINGS.map(Ending::name)))];
    let squeezes = skeleton.chance(0.5);

    let lead = bones.lead;
    let second = band.programs(Part::Second).into_iter().chain(SECONDS).find(|p| *p != lead && SECONDS.contains(p)).unwrap();
    let instruments = vec![
        Instrument { name: "bass", program: band.program(Part::Bass, &[], FINGER_BASS), channel: CH_BASS, role: Role::Pluck, low: 36, high: 60, reverb: 20, pan: 0, level: -5.0 },
        Instrument { name: "tambura", program: band.program(Part::Figure, &[], STEEL_GUITAR), channel: CH_FIGURE, role: Role::Pluck, low: 45, high: 64, reverb: 35, pan: -26, level: -6.0 },
        Instrument { name: "lead", program: lead, channel: CH_LEAD, role: Role::Melody, low: 58, high: 92, reverb: 30, pan: 0, level: 6.0 },
        Instrument { name: "second", program: second, channel: CH_SECOND, role: Role::Doubling, low: 55, high: 91, reverb: 35, pan: 28, level: 3.0 },
        Instrument { name: "accordion", program: band.program(Part::Accordion, &[], ACCORDION), channel: CH_CHORDS, role: Role::Sustain, low: 52, high: 71, reverb: 60, pan: 40, level: -6.0 },
        Instrument { name: "the tune doubled", program: band.program(Part::Doubler, &[], TENOR_SAX), channel: CH_DOUBLE, role: Role::Doubling, low: 58, high: 92, reverb: 40, pan: -36, level: 1.0 },
        Instrument { name: "tapan", program: band.program(Part::Drums, &[], KIT), channel: CH_KIT, role: Role::Percussion, low: BEATER, high: SWITCH, reverb: 25, pan: -6, level: -12.0 },
    ];
    let mut score = Score::new(bones.key, meter, tempo, instruments, ROOM_S);
    score.lead = Some(CH_LEAD);
    score.feeling = Some(&JOY);
    score.story = manner.name();
    score.played_by(band, &[(CH_BASS, Part::Bass), (CH_FIGURE, Part::Figure), (CH_LEAD, Part::Lead), (CH_SECOND, Part::Second), (CH_CHORDS, Part::Accordion), (CH_DOUBLE, Part::Doubler), (CH_KIT, Part::Drums)]);
    score.harmony = tune.chords.clone();
    let bar = score.bar();
    let form = Form { reach: JOY.reach(&mut rng.fork(2)), bones, phrases, tune, pace, ending, squeezes, bar };
    score.summary = said(&form, manner, opening, second);
    sections(&mut score, &form);

    melody(&mut score, &form, &mut rng.fork(3));
    step(&mut score, &form, &mut rng.fork(4));
    chords(&mut score, &form, &mut rng.fork(5));
    tread(&mut score, &form, &mut rng.fork(6));
    stops(&mut score, &form, &mut rng.fork(7));
    form.reach.strike(&mut score, |tick| form.tension(tick / bar));
    score.mark_phrases(0, form.bars());
    quicken(&mut score, &form);
    end(&mut score, &form, &mut rng.fork(8));
    match opening {
        Opening::Straight => {}
        Opening::Tapan => tapan(&mut score, &form, &mut rng.fork(9)),
        Opening::Taksim => taksim(&mut score, &form, &mut rng.fork(9)),
    }
    score.finish();
    (score, form)
}

/// The dance as it says itself.
fn said(form: &Form, manner: Manner, opening: Opening, second: u8) -> String {
    let kolena = form.phrases.iter().filter_map(|p| if let Pair::Kolyano(k) = p.pair { Some(k + 1) } else { None }).max().unwrap_or(0);
    let holds: Vec<&str> = form
        .phrases
        .iter()
        .filter_map(|p| match p.turn {
            Turn::Held(Hold::Roll) => Some("a roll"),
            Turn::Held(Hold::Climb) => Some("a climb"),
            Turn::Held(Hold::Threes) => Some("a run of threes"),
            Turn::Held(Hold::Stop) => Some("a hush"),
            _ => None,
        })
        .collect();
    let solo = if form.phrases.iter().any(|p| p.turn == Turn::Solo) { ", the lead's own turn over a vamp after the first round" } else { "" };
    format!(
        "{} on the {}: {kolena} kolena passed between the {} and the {}{solo}; the close held back on {}; opens {}, {}, ends on {}",
        manner.name(),
        form.bones.groove.name,
        instrument(form.bones.lead),
        instrument(second),
        holds.join(", "),
        opening.name(),
        form.pace.name(),
        form.ending.name(),
    )
}

/// The sections, named for whose turn it is, the level going with the
/// tension: a half-phrase at a time, and bar by bar where the answer is
/// held back.
fn sections(score: &mut Score, form: &Form) {
    let mut b = 0;
    while b < form.bars() {
        let n = if form.held(b).is_some() { 1 } else { BARS / 2 };
        let tension = (b..b + n).map(|b| form.tension(b)).sum::<f32>() / n as f32;
        score.sections.push(Section { name: form.phrase(b).turn.name(), start: b * form.bar, end: (b + n) * form.bar, trim: form.reach.level(tension), level: None, rings: false });
        b += n;
    }
}

/// How a tone of the tune is played.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Sung,
    Detached,
    /// The lead's own turn.
    Free,
}

/// The tune from end to end as one line, whoever plays it: the lead, or the
/// second where it asks; doubled in unison, or a third under, where the turn
/// is theirs together. The line is repaired whole, so passing it on is no
/// leap on after a leap.
fn melody(score: &mut Score, form: &Form, rng: &mut Rng) {
    let (lo, hi) = TUNE;
    let mut line: Vec<(Placed, Way)> = Vec::new();
    let mut answered: Option<solo::Shape> = None;
    let mut i = 0;
    while i < form.phrases.len() {
        let from = i;
        let p = &form.phrases[i];
        i += 1;
        if p.turn == Turn::Solo {
            while form.phrases.get(i).is_some_and(|p| p.turn == Turn::Solo) {
                i += 1;
            }
            line.extend(turn(score, from as u32 * BARS, i as u32 * BARS, &mut answered, rng).into_iter().map(|n| (n, Way::Free)));
            continue;
        }
        let way = if p.sung { Way::Sung } else { Way::Detached };
        for n in form.tune.run(score, from as u32 * BARS, i as u32 * BARS, lo, hi, p.sung) {
            match line.last_mut() {
                // A sung tone on the pitch of the one it follows is held.
                Some((m, Way::Sung)) if way == Way::Sung && m.2 == n.2 && m.0 + m.1 >= n.0 => m.1 = n.0 + n.1 - m.0,
                _ => line.push((n, way)),
            }
        }
    }
    let mut placed: Vec<Placed> = line.iter().map(|(n, _)| *n).collect();
    form.tune.repair(score, &mut placed, lo, hi);
    // The line a listener follows through a run, its tones longer than a
    // sixteenth, answers its leaps too.
    let heard: Vec<usize> = (0..placed.len()).filter(|k| placed[*k].1 > E / 2).collect();
    let mut skeleton: Vec<Placed> = heard.iter().map(|k| placed[*k]).collect();
    form.tune.repair(score, &mut skeleton, lo, hi);
    for (k, n) in heard.iter().zip(skeleton) {
        placed[*k] = n;
    }

    // The more tension the more notes to the tune: a held tone turned about
    // the one over it and led on into the next.
    let mut ways: Vec<Way> = line.iter().map(|(_, w)| *w).collect();
    let mut k = 0;
    while k < placed.len() {
        let (start, len, pitch) = placed[k];
        let tension = form.tension(start / form.bar);
        let busier = ((tension - 0.35) * 1.8).clamp(0.0, 0.9);
        if ways[k] == Way::Detached && (2 * E..=3 * E).contains(&len) && form.held(start / form.bar).is_none() && rng.chance(busier) {
            let key = score.key_at(start);
            let d = key.absolute_degree(pitch).unwrap();
            let on = placed.get(k + 1).filter(|n| n.0 / form.bar == start / form.bar).and_then(|n| key.absolute_degree(n.2)).map_or(d, |n| n);
            let mut turned = vec![(start, E, pitch), (start + E, E / 2, key.pitch(d + 1, 4)), (start + E + E / 2, E / 2, pitch)];
            if len == 3 * E {
                turned.extend([(start + 2 * E, E / 2, key.pitch(d - 1, 4)), (start + 2 * E + E / 2, E / 2, key.pitch(d + (on - d).signum(), 4))]);
            }
            let n = turned.len();
            placed.splice(k..=k, turned);
            ways.splice(k..=k, std::iter::repeat_n(Way::Detached, n));
            k += n;
        } else {
            k += 1;
        }
    }

    // The second asks an octave down where all it is given lies there.
    let reach = score.instrument(CH_SECOND).low;
    let asks = |tick: u32| {
        let p = form.phrase(tick / form.bar);
        p.turn == Turn::Handed && p.asks
    };
    let down = placed.iter().filter(|n| asks(n.0)).all(|n| n.2 >= reach + 12);
    for (k, (start, len, pitch)) in placed.iter().copied().enumerate() {
        let way = ways[k];
        let strong = score.strong(start);
        let (held, accent) = match way {
            Way::Sung => (len - E / 8, -2),
            Way::Detached if len <= E / 2 => (len - 10, -8),
            Way::Detached => (if len >= form.bar { len - E / 2 } else if len >= 3 * E { 2 * E } else { len - E / 2 }, if strong { 3 } else { -3 }),
            Way::Free => (if len <= E / 2 { len.saturating_sub(10) } else { len - E / 8 }, if len >= 2 * E { 6 } else if strong { 2 } else { -8 }),
        };
        if asks(start) {
            score.add(Note { start, len: held, pitch: if down { pitch - 12 } else { pitch }, vel: vel(accent, rng), channel: CH_SECOND });
            continue;
        }
        score.add(Note { start, len: held, pitch, vel: vel(accent, rng), channel: CH_LEAD });
        let turn = form.phrase(start / form.bar).turn;
        if matches!(turn, Turn::Unison | Turn::Held(Hold::Climb | Hold::Threes)) {
            let high = score.instrument(CH_DOUBLE).high;
            score.add(Note { start, len: held, pitch: if pitch > high { pitch - 12 } else { pitch }, vel: vel(accent - 8, rng), channel: CH_DOUBLE });
        }
        if turn == Turn::Thirds {
            if let Some(third) = third_under(score, start, pitch).filter(|p| *p >= reach) {
                score.add(Note { start, len: held, pitch: third, vel: vel(accent - 8, rng), channel: CH_SECOND });
            }
        }
    }
}

/// The tone a third under `pitch` as `tick` hears it, on a strong beat the
/// chord's tone nearest that.
fn third_under(score: &Score, tick: u32, pitch: u8) -> Option<u8> {
    let key = score.key_at(tick);
    if score.strong(tick) {
        let chord = score.chord_at(tick);
        return (pitch.saturating_sub(9)..=pitch.saturating_sub(3)).rev().find(|p| chord.holds(&key, *p));
    }
    key.absolute_degree(pitch).map(|d| key.pitch(d - 2, 4))
}

/// The lead's turn over the vamp through bars `a..z`, as a wedding band's
/// soloist takes it (`solo::BALKAN`): sixteenths regrouped against the limp,
/// turns and trills about a tone, cells sequenced, phrases of two or four
/// bars each closed on a held tone, faster as it goes; every strong beat's
/// tone on the bar's chord. A second turn answers the first.
fn turn(score: &Score, a: u32, z: u32, answered: &mut Option<solo::Shape>, rng: &mut Rng) -> Vec<Placed> {
    let player = &solo::BALKAN;
    let shape = match answered {
        Some(to) => solo::Shape::answer(to, player, rng),
        None => solo::Shape::draw(player, rng),
    };
    let mut line = solo::turn(score, a, z, TUNE, player, &shape, rng);
    for i in 0..line.len() {
        let n = line[i];
        let key = score.key_at(n.0);
        let chord = score.chord_at(n.0);
        if score.strong(n.0) && !chord.holds(&key, n.2) {
            let prev = i.checked_sub(1).map(|j| line[j].2);
            let next = line.get(i + 1).map(|m| m.2);
            line[i].2 = tune::bent_apart(&key, chord, n.2, prev, next, TUNE.0, TUNE.1);
        }
    }
    *answered = Some(shape);
    line
}

/// The dance's step, what its dancers step to: the bass on every group's
/// first eighth, the chord's root and its fifth by turns, let ring until the
/// group is nearly out, and the tambura's chord on the eighths between,
/// short. Under a lone player the bass keeps to the bar and the long group
/// and the tambura to one strum in each; under all of the band the strum
/// falls on the beat too. A pattern the same every bar is no accompaniment,
/// so a phrase is played as one: whole, then with a pickup into the long
/// group, then light, on the bar and the long group alone, then walking by
/// step through its last group to the next bar's root, the tambura holding
/// its chord over it. The nearer the band is to a landing the busier both
/// are, the bass answering itself inside every group and the tambura
/// doubling its strokes. Where the answer is held back they strike the first
/// beat and leave the bar, or the first of every three.
fn step(score: &mut Score, form: &Form, rng: &mut Rng) {
    let key = score.key;
    let groove = form.bones.groove;
    let last_group = groove.eighths() - *groove.groups.last().unwrap() as u32;
    let into_long = groove.dum.get(1).map(|d| d - 1).filter(|e| !score.meter.strong(*e));
    for b in 0..form.bars() {
        let tension = form.tension(b);
        let bar = b * form.bar;
        let chord = form.chord(b);
        let strum: Vec<u8> = chord.pitches_within(&key, 50, 64).into_iter().take(3).collect();
        let root = at_degree(&key, chord, chord.root, 38, 50, 43);
        // The fifth on whichever side of the root is nearer the middle.
        let fifth = at_degree(&key, chord, chord.root + 4, 36, 55, if root >= 44 { root - 5 } else { root + 7 });
        if let Some(hold) = form.held(b) {
            let struck = match hold {
                Hold::Roll => b % BARS == 0,
                Hold::Climb => true,
                Hold::Stop => b % BARS < 3,
                Hold::Threes => {
                    let eighths = groove.eighths();
                    for e in (0..eighths).filter(|e| (b % BARS * eighths + e) % 3 == 0 && b % BARS < 3) {
                        let accent = -4 + 4 * (b % BARS) as i32;
                        score.add(Note { start: bar + e * E, len: E, pitch: root, vel: vel(accent, rng), channel: CH_BASS });
                        for p in &strum {
                            score.add(Note { start: bar + e * E, len: E / 2, pitch: *p, vel: vel(accent, rng), channel: CH_FIGURE });
                        }
                    }
                    b % BARS == 3
                }
            };
            if struck {
                let (accent, len) = if hold == Hold::Stop { (-14, 2 * E) } else { (6, E) };
                score.add(Note { start: bar, len, pitch: root, vel: vel(accent, rng), channel: CH_BASS });
                for p in &strum {
                    score.add(Note { start: bar, len: E, pitch: *p, vel: vel(accent - 4, rng), channel: CH_FIGURE });
                }
            }
            continue;
        }
        let role = variation::role(b);
        let light = role == Bar::Plain || tension < 0.3;
        let mut at = 0;
        for (k, g) in groove.groups.iter().enumerate() {
            let len = *g as u32;
            let walks = role == Bar::Cadence && at == last_group;
            if !light || walks || groove.dum.contains(&at) {
                let pitch = if k % 2 == 0 { root } else { fifth };
                let held = if walks { E * 3 / 4 } else { len * E * 3 / 4 };
                let answers = tension >= 0.6 && !walks && role != Bar::Plain;
                score.add(Note { start: bar + at * E, len: if answers { E * 3 / 4 } else { held }, pitch, vel: vel(if k == 0 { 0 } else { -6 }, rng), channel: CH_BASS });
                if answers {
                    let other = if pitch == root { fifth } else { root };
                    score.add(Note { start: bar + (at + len - 1) * E, len: E * 3 / 4, pitch: other, vel: vel(-10, rng), channel: CH_BASS });
                }
            }
            if walks {
                let next = if b + 1 < form.bars() { form.chord(b + 1) } else { Chord::triad(0) };
                let to = key.standing_degree(at_degree(&key, next, next.root, 38, 50, 43));
                let key = key.under(chord);
                // Up to a root over the middle and down to one under it.
                let from = if key.pitch(to, 4) >= 44 { -1 } else { 1 };
                for i in 1..len {
                    score.add(Note { start: bar + (at + i) * E, len: E * 3 / 4, pitch: key.pitch(to + from * (len - i) as i32, 4), vel: vel(-10, rng), channel: CH_BASS });
                }
            }
            at += len;
        }
        if let Some(e) = into_long.filter(|_| role == Bar::Variant && tension < 0.6) {
            score.add(Note { start: bar + e * E, len: E * 3 / 4, pitch: fifth, vel: vel(-12, rng), channel: CH_BASS });
        }
        // The eighths after the bass's own strokes, where one player leads.
        let sparse: Vec<u32> = groove.dum.iter().map(|d| d + 1).collect();
        for e in 0..groove.eighths() {
            let between = groove.chord.contains(&e);
            let full = tension >= 0.75 && score.meter.strong(e) && role != Bar::Plain;
            if !(between && (tension >= 0.3 || sparse.contains(&e) && role != Bar::Plain) || full) {
                continue;
            }
            let holds = role == Bar::Cadence && e > last_group;
            if holds && e > last_group + 1 {
                continue;
            }
            let len = if holds { (groove.eighths() - e) * E * 3 / 4 } else { E / 2 - 20 };
            for p in &strum {
                score.add(Note { start: bar + e * E, len, pitch: *p, vel: vel(if full { -8 } else if role == Bar::Plain { -18 } else { -14 }, rng), channel: CH_FIGURE });
                // Down and up, where all of the band is in.
                if tension >= 0.6 && between && !holds && role != Bar::Plain {
                    score.add(Note { start: bar + e * E + E / 2, len: E / 2 - 20, pitch: *p, vel: vel(-22, rng), channel: CH_FIGURE });
                }
            }
        }
    }
}

/// The accordion's chords: held a bar at a time and carried across the bar
/// where the next chord keeps them, once more than one player is in; where
/// the band is full, squeezed off the beat with the tambura instead in the
/// plays that have it so. Where the answer is held back it holds, and is
/// pressed harder every bar till it is let go.
fn chords(score: &mut Score, form: &Form, rng: &mut Rng) {
    let key = score.key;
    let groove = form.bones.groove;
    let mut voices: Option<Vec<u8>> = None;
    for b in 0..form.bars() {
        let tension = form.tension(b);
        let bar = b * form.bar;
        let held = form.held(b);
        if held == Some(Hold::Stop) || (held.is_none() && tension < 0.35) {
            voices = None;
            continue;
        }
        let chord = form.chord(b);
        // Each voice moves to the nearest tone of the next chord.
        let mut candidates = chord.pitches_within(&key, 55, 71);
        let next: Vec<u8> = match &voices {
            Some(prev) => prev
                .iter()
                .map(|v| {
                    let i = (0..candidates.len()).min_by_key(|i| candidates[*i].abs_diff(*v)).unwrap();
                    candidates.remove(i)
                })
                .collect(),
            None => candidates.iter().copied().take(3).collect(),
        };
        if held.is_some() {
            for p in &next {
                score.add(Note { start: bar, len: form.bar - E / 8, pitch: *p, vel: vel(-16 + 7 * (b % BARS) as i32, rng), channel: CH_CHORDS });
            }
        } else if form.squeezes && tension >= 0.6 {
            for e in groove.chord {
                for p in &next {
                    score.add(Note { start: bar + e * E, len: E / 2, pitch: *p, vel: vel(-10, rng), channel: CH_CHORDS });
                }
            }
        } else {
            for p in &next {
                score.hold(Note { start: bar, len: form.bar + E / 8, pitch: *p, vel: vel(-18, rng), channel: CH_CHORDS });
            }
        }
        voices = Some(next);
    }
}

/// The tapan as a dance is drummed: the big stick soft on the bar's first
/// beat and the dance's long group, the slow pulse a dancer counts, and the
/// thin switch light over it, running more the more there is under way —
/// not at all under a player alone at the lowest, then the other groups'
/// first beats, their pickups, every eighth. A phrase's variant bar answers
/// with the big stick, softly, under the switch's first stroke; its cadence
/// doubles the switch through the last group into the next phrase. Where
/// the answer is held back it is the switch that says something is coming:
/// a roll growing through the bars, or sixteenths gathering under the tune.
fn tread(score: &mut Score, form: &Form, rng: &mut Rng) {
    let groove = form.bones.groove;
    let eighths = groove.eighths();
    let last_group = eighths - *groove.groups.last().unwrap() as u32;
    for b in 0..form.bars() {
        let tension = form.tension(b);
        let bar = b * form.bar;
        let k = b % BARS;
        let beat = |score: &mut Score, e: u32, accent: i32, rng: &mut Rng| score.add(Note { start: bar + e * E, len: E - 20, pitch: BEATER, vel: vel(accent, rng), channel: CH_KIT });
        match form.held(b) {
            Some(Hold::Roll) => {
                if k == 0 {
                    beat(score, 0, 6, rng);
                }
                let from = if k == 0 { score.meter.strong_eighths()[1] } else { 0 };
                let at = |x: f32| (k as f32 + x) / BARS as f32;
                variation::roll(score, CH_KIT, SWITCH, bar + from * E, 2 * (eighths - from), |x| vel(-34 + (40.0 * at(x)) as i32, rng));
                continue;
            }
            Some(Hold::Climb) => {
                beat(score, 0, 2 * k as i32, rng);
                let doubled = k >= 2;
                let count = if doubled { 2 * (eighths - 1) } else { eighths - 1 };
                for i in 0..count * (k > 0) as u32 {
                    let start = bar + E + if doubled { i * E / 2 } else { i * E };
                    score.add(Note { start, len: E / 2 - 10, pitch: SWITCH, vel: vel(-26 + 6 * k as i32, rng), channel: CH_KIT });
                }
                continue;
            }
            Some(Hold::Threes) => {
                for e in (0..eighths).filter(|_| k < 3) {
                    if (k * eighths + e) % 3 == 0 {
                        beat(score, e, 4 * k as i32 - 2, rng);
                    } else {
                        score.add(Note { start: bar + e * E, len: E / 2 - 10, pitch: SWITCH, vel: vel(-22 + 4 * k as i32, rng), channel: CH_KIT });
                    }
                }
                if k == 3 {
                    beat(score, 0, 8, rng);
                    variation::roll(score, CH_KIT, SWITCH, bar + last_group * E, 2 * (eighths - last_group), |x| vel(-20 + (18.0 * x) as i32, rng));
                }
                continue;
            }
            Some(Hold::Stop) => {
                if k < 3 {
                    beat(score, 0, -8 - 5 * k as i32, rng);
                }
                continue;
            }
            None => {}
        }
        let role = variation::role(b);
        let doubles = role == Bar::Cadence && tension >= 0.3;
        for (i, d) in groove.dum.iter().enumerate() {
            if i == 0 || tension >= 0.2 || role == Bar::Cadence {
                beat(score, *d, if i == 0 { 2 } else { -4 }, rng);
            }
        }
        for e in 0..eighths {
            if groove.dum.contains(&e) || (doubles && e >= last_group) {
                continue;
            }
            let accent = if score.meter.strong(e) && tension >= 0.12 {
                -8
            } else if groove.tek.contains(&e) && tension >= 0.35 {
                -16
            } else if tension >= 0.5 {
                -24
            } else {
                continue;
            };
            score.add(Note { start: bar + e * E, len: E / 2 - 10, pitch: SWITCH, vel: vel(accent, rng), channel: CH_KIT });
            if tension >= 0.65 && !score.meter.strong(e) && role != Bar::Plain {
                score.add(Note { start: bar + e * E + E / 2, len: E / 2 - 10, pitch: SWITCH, vel: vel(-28, rng), channel: CH_KIT });
            }
        }
        if let Some(i) = groove.tek.first().filter(|_| role == Bar::Variant) {
            beat(score, *i, -18, rng);
        }
        if doubles {
            let from = last_group + groove.dum.contains(&last_group) as u32;
            variation::roll(score, CH_KIT, SWITCH, bar + from * E, 2 * (eighths - from), |x| vel(-24 + (12.0 * x) as i32, rng));
        }
    }
}

/// The band's stops: the last bar of every hold, after its first group, but
/// for the lead's pickup and, where the drum is what is rolling, the drum;
/// and where a pair ends on one, the lead left alone with its close, the
/// switch filling the last group behind it as often as not.
fn stops(score: &mut Score, form: &Form, rng: &mut Rng) {
    let eighths = score.meter.eighths();
    let first = form.bones.groove.groups[0] as u32 * E;
    let last_group = eighths - *form.bones.groove.groups.last().unwrap() as u32;
    for (i, p) in form.phrases.iter().enumerate() {
        let b = (i as u32 + 1) * BARS - 1;
        match p.turn {
            Turn::Held(Hold::Stop) => score.hush(b, first, &[CH_LEAD]),
            Turn::Held(_) => score.hush(b, first, &[CH_LEAD, CH_KIT]),
            _ if p.stops => {
                score.hush(b, first, &[CH_LEAD, CH_SECOND, CH_DOUBLE]);
                if rng.chance(0.5) {
                    variation::roll(score, CH_KIT, SWITCH, b * form.bar + last_group * E, 2 * (eighths - last_group), |x| vel(-22 + (18.0 * x) as i32, rng));
                }
            }
            _ => {}
        }
    }
}

/// How much faster the dance is at each step than at the one before, and
/// the most it presses on in all: a band pushes its dancers a phrase at
/// a time, never smoothly, so the meter holds.
const PRESS: f32 = 0.05;
const PRESS_MOST: f32 = 0.2;

/// The dance's tempo as its `Pace` moves it, a step at a phrase's first
/// bar: pressing on through the last quarter; a step at every new figure;
/// a step a pair from the first to the most at the last; or a step a pair
/// two thirds through, no further than the most, and down a step a pair
/// from there, part of the way back.
fn quicken(score: &mut Score, form: &Form) {
    let base = score.eighth_bpm;
    let n = form.phrases.len();
    // The phrases a pair opens on.
    let heads: Vec<usize> = (0..n).filter(|i| form.phrases[*i].asks).collect();
    let pairs = heads.len();
    let steps: Vec<(usize, f32)> = match form.pace {
        Pace::Steady => Vec::new(),
        Pace::Press => (0..n).filter(|i| *i >= n * 3 / 4).enumerate().map(|(k, i)| (i, PRESS * (k + 1) as f32)).collect(),
        Pace::Steps => heads.windows(2).filter(|w| form.phrases[w[0]].pair != form.phrases[w[1]].pair).enumerate().map(|(k, w)| (w[1], PRESS * (k + 1) as f32)).collect(),
        Pace::Build => heads.iter().enumerate().skip(1).map(|(k, i)| (*i, PRESS_MOST * k as f32 / (pairs - 1) as f32)).collect(),
        Pace::Arch => {
            let peak = (pairs * 2 / 3).max(1);
            heads.iter().enumerate().skip(1).map(|(k, i)| (*i, if k <= peak { PRESS * k as f32 } else { PRESS * peak as f32 - PRESS * (k - peak) as f32 })).collect()
        }
    };
    for (i, faster) in steps {
        score.tempo.push((i as u32 * BARS * form.bar, base * (1.0 + faster.clamp(0.0, PRESS_MOST))));
    }
    // Where the answer is held back everyone pushes, a little more every
    // bar, or lets it die; and the tune lands in tempo.
    for b in (0..form.bars()).filter(|b| b % BARS == 0) {
        let Some(hold) = form.held(b) else { continue };
        let now = score.bpm_at(b * form.bar);
        let after = score.bpm_at((b + BARS) * form.bar);
        for k in 0..BARS {
            let by = if hold == Hold::Stop { -LETS } else { PUSHES } * (k + 1) as f32;
            score.tempo.push(((b + k) * form.bar, now * (1.0 + by)));
        }
        if !score.tempo.iter().any(|(t, _)| *t == (b + BARS) * form.bar) {
            score.tempo.push(((b + BARS) * form.bar, after));
        }
        score.tempo.sort_by_key(|(t, _)| *t);
    }
}

/// How much quicker each bar of a hold is than the one before, and how much
/// slower where it dies down.
const PUSHES: f32 = 0.03;
const LETS: f32 = 0.04;

/// The opening: the tapan alone for a bar, its big stick on the bar and the
/// long group and its switch on the others, so the dancers have the step
/// before the band comes in.
fn tapan(score: &mut Score, form: &Form, rng: &mut Rng) {
    let groove = form.bones.groove;
    score.delay(&[Chord::triad(0)]);
    let bar = score.bar();
    score.sections.insert(0, Section { name: "the tapan", start: 0, end: bar, trim: form.reach.level(1.0), level: None, rings: false });
    for i in groove.dum {
        score.add(Note { start: i * E, len: E - 20, pitch: BEATER, vel: vel(if *i == 0 { 8 } else { 0 }, rng), channel: CH_KIT });
    }
    for i in groove.tek {
        score.add(Note { start: i * E, len: E / 2, pitch: SWITCH, vel: vel(-4, rng), channel: CH_KIT });
    }
}

/// The taksim: the lead alone in free time over the accordion's held
/// tonic, two of the dance's bars taken at under half its pace and
/// wavering beat to beat — a tone high in the mode held, falling by
/// runs to rest on home — before the dance comes in at its own tempo.
fn taksim(score: &mut Score, form: &Form, rng: &mut Rng) {
    let tonic = Chord::triad(0);
    score.delay(&[tonic; TAKSIM_BARS as usize]);
    let bar = score.bar();
    let key = score.key;
    score.sections.insert(0, Section { name: "taksim", start: 0, end: TAKSIM_BARS * bar, trim: form.reach.level(0.5), level: None, rings: false });
    let root = at_degree(&key, tonic, 0, 52, 64, 57);
    let fifth = at_degree(&key, tonic, 4, root + 1, 71, root + 7);
    for p in [root, fifth] {
        score.add(Note { start: 0, len: TAKSIM_BARS * bar + E / 8, pitch: p, vel: vel(-22, rng), channel: CH_CHORDS });
    }
    let home = key.absolute_degree(tune::home_tonic(&key, TUNE.0, TUNE.1)).unwrap();
    let mut line = phrased(score, (0, TAKSIM_BARS), |x| home + (5.0 * (1.0 - x)).round() as i32, 0.3, 0.6, rng);
    form.tune.repair(score, &mut line, TUNE.0, TUNE.1);
    for (start, len, pitch) in line {
        let accent = if len >= 2 * E { 6 } else if score.strong(start) { 2 } else { -8 };
        let len = if len <= E / 2 { len.saturating_sub(10) } else { len - E / 8 };
        score.add(Note { start, len, pitch, vel: vel(accent, rng), channel: CH_LEAD });
    }
    let base = score.eighth_bpm;
    let beats: Vec<u32> = (0..TAKSIM_BARS * bar).filter(|t| score.strong(*t)).collect();
    for t in beats {
        score.tempo.push((t, base * rng.range(34, 48) as f32 / 100.0));
    }
    if !score.tempo.iter().any(|(t, _)| *t == TAKSIM_BARS * bar) {
        score.tempo.push((TAKSIM_BARS * bar, base));
    }
    score.tempo.sort_by_key(|(t, _)| *t);
}

/// A free line over bars `a..z`, a group at a time: each group opening on
/// the tone of its bar's chord nearest the `contour` there, from 0 to 1
/// across the span, and running on to the next by steps — in sixteenths
/// with chance `busy` through the middle of the span, else in eighths —
/// or held through the group with chance `held`, and always through a
/// phrase's last group; the last group holds to the end.
fn phrased(score: &Score, (a, z): (u32, u32), contour: impl Fn(f32) -> i32, busy: f32, held: f32, rng: &mut Rng) -> Vec<Placed> {
    let bar = score.bar();
    let strong = score.meter.strong_eighths();
    let eighths = score.meter.eighths();
    let spans: Vec<(u32, u32)> = strong.iter().enumerate().map(|(g, s)| (*s, strong.get(g + 1).copied().unwrap_or(eighths) - s)).collect();
    let groups: Vec<(u32, u32)> = (a..z).flat_map(|b| spans.iter().map(move |(s, len)| (b * bar + s * E, *len))).collect();
    let n = groups.len();
    let firsts: Vec<i32> = groups
        .iter()
        .enumerate()
        .map(|(i, (t, _))| {
            let key = score.key_at(*t);
            let chord = score.chord_at(*t);
            let want = if i + 1 == n { key.absolute_degree(tune::home_tonic(&key, TUNE.0, TUNE.1)).unwrap() } else { contour(i as f32 / (n - 1).max(1) as f32) };
            (want - 3..=want + 3).filter(|d| chord.holds(&key, key.pitch(*d, 4)) && (TUNE.0..=TUNE.1).contains(&key.pitch(*d, 4))).min_by_key(|d| ((d - want).abs(), *d)).unwrap_or(want)
        })
        .collect();
    let mut line = Vec::new();
    for (i, (t, len)) in groups.iter().enumerate() {
        let key = score.key_at(*t);
        let x = i as f32 / n as f32;
        let breath = variation::role(t / bar) == Bar::Cadence && *t % bar + len * E == bar;
        if i + 1 == n || breath || rng.chance(held) {
            let to = if i + 1 == n { z * bar } else { t + len * E };
            line.push((*t, to - t, key.pitch(firsts[i], 4)));
            continue;
        }
        let count = if (0.3..0.85).contains(&x) && rng.chance(busy) { len * 2 } else { *len };
        let unit = len * E / count;
        let tones = std::iter::once(firsts[i]).chain(run_between(firsts[i], firsts[i + 1], count));
        for (k, d) in tones.enumerate() {
            line.push((t + k as u32 * unit, unit, key.pitch(d, 4)));
        }
    }
    line
}

/// The dance's ending, as its `Ending` has it. The stop: the band strikes
/// the tonic on the downbeat after the last cadence, once, short, and the
/// room rings. The tag plays the last four bars twice more first. The held
/// tone strikes it and holds it a bar under a fermata. The run: a bar on the
/// dominant's chord — the v of the minor, the minor vii of Hijaz, the home a
/// Balkan close comes from — where the band strikes it on the bar, holds,
/// and over its last group runs down together through the mode to the
/// tonic's neighbour, the switch rolling up into it; then one stroke on the
/// tonic by everyone. The tonic's third is the mode's own, major in Hijaz.
fn end(score: &mut Score, form: &Form, rng: &mut Rng) {
    let bar = form.bar;
    let at = form.bars();
    let key = score.key;
    let eighths = score.meter.eighths();
    let groups = form.bones.groove.groups;
    let tonic = Chord::triad(0);
    let trim = form.reach.level(1.0);
    let short = groups[0] as u32 * E - E / 8;
    score.mark_coda(at);
    let ring = |score: &mut Score, from: u32| {
        score.sections.push(Section { name: "end", start: from * bar, end: (from + RING_BARS) * bar, trim, level: None, rings: true });
        score.harmony.extend((0..RING_BARS).map(|_| tonic));
    };
    match form.ending {
        Ending::Stop => {
            ring(score, at);
            strike(score, at * bar, short, rng);
        }
        Ending::Tag => {
            for _ in 0..2 {
                let start = score.again(at - BARS, at);
                score.sections.push(Section { name: "tag", start: start * bar, end: (start + BARS) * bar, trim, level: None, rings: false });
            }
            let end = score.harmony.len() as u32;
            ring(score, end);
            strike(score, end * bar, short, rng);
        }
        Ending::Held => {
            let slower = score.bpm_at(at * bar - 1) / 2.0;
            score.tempo.push((at * bar, slower));
            ring(score, at);
            strike(score, at * bar, bar - E / 4, rng);
        }
        Ending::Run => {
            let hit_at = at + 1;
            let group = *groups.last().unwrap() as u32;
            let last_group = eighths - group;
            let toward = Chord::triad(if key.mode == Mode::Hijaz { 6 } else { 4 });
            score.sections.push(Section { name: "run", start: at * bar, end: hit_at * bar, trim, level: None, rings: false });
            score.harmony.push(toward);
            ring(score, hit_at);
            // The run starts on the dominant chord's tone nearest twice the
            // group's eighths over the tonic, so it fills the group in even
            // strokes, and steps down to the neighbour.
            let top = (2 * group as i32..).find(|d| toward.degrees().iter().any(|c| c.rem_euclid(7) == d.rem_euclid(7))).unwrap();
            let start = at * bar;
            let unit = group * E / top as u32;
            let runs = [(CH_LEAD, tune::home_tonic(&key, TUNE.0, TUNE.1)), (CH_DOUBLE, tune::home_tonic(&key, TUNE.0, TUNE.1)), (CH_BASS, nearest_tonic(&key, 36, 47))];
            for (channel, home) in runs {
                let home = key.absolute_degree(home).unwrap();
                score.add(Note { start, len: last_group * E - E / 8, pitch: key.pitch(home + top, 4), vel: vel(0, rng), channel });
                for (k, d) in (1..=top).rev().enumerate() {
                    score.add(Note { start: start + last_group * E + k as u32 * unit, len: unit, pitch: key.pitch(home + d, 4), vel: vel(-4 + 2 * k as i32, rng), channel });
                }
            }
            for p in toward.pitches_within(&key, 52, 71).into_iter().take(3) {
                score.add(Note { start, len: last_group * E - E / 8, pitch: p, vel: vel(-6, rng), channel: CH_CHORDS });
            }
            for p in toward.pitches_within(&key, 50, 64).into_iter().take(3) {
                score.add(Note { start, len: E, pitch: p, vel: vel(-4, rng), channel: CH_FIGURE });
            }
            score.add(Note { start, len: E - 20, pitch: BEATER, vel: vel(4, rng), channel: CH_KIT });
            variation::roll(score, CH_KIT, SWITCH, start + last_group * E, group * 2, |x| vel(-20 + (24.0 * x) as i32, rng));
            strike(score, hit_at * bar, bar - E / 4, rng);
        }
    }
}

/// The band's last stroke on the tonic at `at`, every voice's tone held
/// `held`: the lead, its double and the second on home, the bass, the
/// accordion and the tambura's strum on the chord, the big stick under it.
fn strike(score: &mut Score, at: u32, held: u32, rng: &mut Rng) {
    let key = score.key;
    let tonic = Chord::triad(0);
    let home = tune::home_tonic(&key, TUNE.0, TUNE.1);
    for channel in [CH_LEAD, CH_DOUBLE, CH_SECOND] {
        score.add(Note { start: at, len: held, pitch: home, vel: vel(4, rng), channel });
    }
    score.add(Note { start: at, len: (2 * E).min(held), pitch: nearest_tonic(&key, 36, 55), vel: vel(4, rng), channel: CH_BASS });
    for p in tonic.pitches_within(&key, 52, 71).into_iter().take(3) {
        score.add(Note { start: at, len: held, pitch: p, vel: vel(-4, rng), channel: CH_CHORDS });
    }
    for p in tonic.pitches_within(&key, 50, 64).into_iter().take(3) {
        score.add(Note { start: at, len: (2 * E).min(held), pitch: p, vel: vel(0, rng), channel: CH_FIGURE });
    }
    score.add(Note { start: at, len: 2 * E, pitch: BEATER, vel: vel(8, rng), channel: CH_KIT });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pieces::Setting;
    use crate::score::Mark;

    fn play(seed: u64) -> (Score, Form) {
        compose(&Params { setting: Setting::None, ..Params::of(crate::pieces::find("folk-dance").unwrap(), seed) })
    }

    /// Every kolyano comes twice running in the first round — but the
    /// last pair of a dance that returns, which is its first — and the
    /// lead's turn only after the round.
    #[test]
    fn the_kolena_come_twice_and_the_solo_after_them() {
        for (pairs, n, solo, returns) in [(6, 3, false, true), (10, 3, true, false), (12, 4, true, true), (4, 4, true, false), (16, 3, true, true)] {
            let seq = order(pairs, n, solo, returns);
            assert_eq!(seq.len(), pairs);
            let first = seq.iter().position(|p| *p == Pair::Solo).unwrap_or(pairs);
            let kolena = n.min(pairs / 2);
            let round = &seq[..pairs - returns as usize];
            for k in 0..kolena.min(first / 2) {
                assert!(round[2 * k..].iter().take(2).all(|p| *p == Pair::Kolyano(k)), "{seq:?}");
            }
            assert!(first >= 2 * kolena, "{seq:?}: the solo before the first round ends");
            assert!(seq.last() != Some(&Pair::Solo), "{seq:?}: ends on the solo");
            if returns {
                assert_eq!(seq.last(), Some(&Pair::Kolyano(0)), "{seq:?}");
            }
        }
    }

    /// A close is held back somewhere in every dance, and only there does a
    /// pair not come home: the hold never touches home, what follows it
    /// lands there with the tune told by more than one, at the dance's
    /// fullest, and the last pair always does.
    #[test]
    fn a_close_held_back_is_landed_on_together() {
        for seed in 0..48 {
            let (_, form) = play(seed);
            let held = |i: usize| matches!(form.phrases[i].turn, Turn::Held(_));
            assert!((0..form.phrases.len()).any(held), "seed {seed}: never held back");
            assert!(held(form.phrases.len() - 3), "seed {seed}: the last pair lands on nothing");
            for (i, p) in form.phrases.iter().enumerate() {
                let from = i * BARS as usize;
                let chords = &form.tune.chords[from..from + BARS as usize];
                if held(i) {
                    assert!(chords.iter().all(|c| c.root != 0), "seed {seed}: home in a hold");
                    let next = &form.phrases[i + 1];
                    assert!(matches!(next.turn, Turn::Unison | Turn::Thirds) && next.tension.0 == 1.0, "seed {seed}: {:?} after a hold", next.turn);
                    assert_eq!(form.tune.chords[from + BARS as usize].root, 0, "seed {seed}");
                } else if !p.asks && p.turn != Turn::Solo {
                    let hung = i + 1 < form.phrases.len() && held(i + 1);
                    assert_eq!(chords[3].root != 0, hung, "seed {seed} phrase {i}");
                }
            }
        }
    }

    /// The tune keeps its register whoever tells it, and nothing struck
    /// ends past the end, only what is held; the dance ends on home.
    #[test]
    fn a_dance_keeps_its_register_and_its_end() {
        for seed in 0..24 {
            let (score, _) = play(seed);
            for n in score.notes.iter().filter(|n| n.channel == CH_LEAD && n.len >= E / 2) {
                assert!((TUNE.0..=TUNE.1).contains(&n.pitch), "seed {seed}: the tune at {} leaves its register", n.pitch);
            }
            let end = score.end();
            for n in &score.notes {
                let role = score.instrument(n.channel).role;
                assert!(n.end() <= end || role == Role::Sustain, "seed {seed}: {} past the end", score.instrument(n.channel).name);
            }
            assert_eq!(score.harmony.last().unwrap().root, 0);
            assert_eq!(score.marked(Mark::Coda).count(), 1);
        }
    }

    /// The seeds take every manner, turn, hold, opening and ending.
    #[test]
    fn the_dances_are_their_own() {
        let plays: Vec<(Score, Form)> = (0..120).map(play).collect();
        let turned = |t: Turn| plays.iter().any(|(_, f)| f.phrases.iter().any(|p| p.turn == t));
        assert!(TURNS.iter().copied().chain([Turn::Solo]).chain(HOLDS.map(Turn::Held)).all(turned));
        let says = |name: &str| plays.iter().any(|(s, _)| s.summary.contains(name));
        assert!(MANNERS.map(Manner::name).into_iter().chain(OPENINGS.map(Opening::name)).chain(ENDINGS.map(Ending::name)).all(says));
        assert!(plays.iter().any(|(_, f)| f.pace == Pace::Steady) && plays.iter().any(|(_, f)| f.pace != Pace::Steady));
    }
}
