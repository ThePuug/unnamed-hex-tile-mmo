//! The folk dance in a fight: its step marched on, as the armies of its
//! land marched to drums, kettledrums and the zurna. The drums and a low
//! figure are in front. The drums keep a count of their own, in threes or
//! fours across the dance's uneven bar (`Form::cross`), and the kettledrums
//! the other, so all of them pull against each other until a phrase begins. Of the dance's tune there is
//! its opening bar, muttered low by the trombones and higher each time,
//! until near the end the tune is heard whole, once.
//!
//! What it is to make a listener feel is dread, and dread is tension that
//! is not let go. A fight comes in waves (`Act`): something stalks, it
//! presses, the harmony leans — chords further and further from home, the one
//! a semitone over it among them, held against the tonic that never moves
//! under them — and the band stops (`Gap`) before
//! it strikes. A strike lets go of less than was built, and now and then
//! none comes. Only the tune takes the pedal away and goes home. How many
//! waves, how long each act lasts and what stops the band are the seed's
//! (`Manner`), and every part reads the tension from one place
//! (`Form::tension`).

use super::{at_degree, liked, nearest_tonic, vel, Bones, LASTS_S, ROOM_S, TUNE};
use crate::band::{instrument, Part};
use crate::pieces::Params;
use crate::rng::Rng;
use crate::score::{Instrument, Note, Role, Score, Section, TICKS_PER_EIGHTH as E};
use crate::tension::{Reach, DREAD};
use crate::theory::melody;
use crate::theory::phrase;
use crate::theory::{Chord, Key, Meter, Mode, DIATONIC, FLAT};
use crate::tune::{self, Placed, Tune};
use crate::variation::{self, Role as Bar};

/// General MIDI programs, 0-based.
const FINGER_BASS: u8 = 33;
const CELLO: u8 = 42;
const CONTRABASS: u8 = 43;
const TREMOLO: u8 = 44;
const TIMPANI: u8 = 47;
const TROMBONE: u8 = 57;
const TUBA: u8 = 58;
const FRENCH_HORN: u8 = 60;
const TAIKO: u8 = 116;
const TOMS: u8 = 117;
/// The orchestra's kit, and its keys: the concert bass drum and the
/// struck cymbals.
const ORCHESTRA_KIT: u8 = 48;
const CONCERT_DRUM: u8 = 36;
const CYMBAL: u8 = 59;
/// The taiko's two heads.
const LOW_HEAD: u8 = 36;
const HIGH_HEAD: u8 = 43;
/// The toms a run falls down through, high to low.
const FALL: [u8; 3] = [55, 50, 45];

const CH_BASS: u8 = 0;
const CH_LOW: u8 = 1;
const CH_LEAD: u8 = 2;
const CH_TROMBONE: u8 = 3;
const CH_PEDAL: u8 = 4;
const CH_TUBA: u8 = 5;
const CH_STRINGS: u8 = 6;
const CH_TAIKO: u8 = 7;
const CH_TOMS: u8 = 8;
const CH_KIT: u8 = 9;
const CH_TIMPANI: u8 = 10;
const CH_HORN: u8 = 11;

/// The quick third of the dance's tempo, which the dance leaves to it.
const FOUGHT: (f32, f32) = (2.0 / 3.0, 1.0);

const BARS: u32 = phrase::BARS;

/// The bars the last stroke rings after it lands.
const RING_BARS: u32 = 2;

/// Where the trombones mutter the tune.
const GROWL: (u8, u8) = (43, 69);

/// What a phrase of a fight is doing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
    Stalk(Stalk),
    /// The low figure and the drums closing in under the tune's first bar.
    Press,
    /// The chords that want home, against the pedal.
    Lean,
    Strike,
    /// The dance's tune, whole.
    Tune,
}

/// What is heard of a thing that stalks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stalk {
    /// The low figure alone, bare.
    Pulse,
    /// The drum alone, two strokes and a wait.
    Heart,
    /// The lead's one long tone over the pedal.
    Cry,
}

const STALKS: [Stalk; 3] = [Stalk::Pulse, Stalk::Heart, Stalk::Cry];

/// What is left when the band stops before it strikes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Gap {
    Silence,
    /// The kettledrums and the taiko, rolling.
    Roll,
    /// The lead's held cry.
    Cry,
}

const GAPS: [Gap; 3] = [Gap::Silence, Gap::Roll, Gap::Cry];

impl Gap {
    fn name(self) -> &'static str {
        match self {
            Gap::Silence => "silence",
            Gap::Roll => "a roll",
            Gap::Cry => "a cry",
        }
    }
}

/// How a play's waves go, which the seed draws first of all that is not
/// the dance's bones.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Manner {
    /// Few waves, long in the pressing and the leaning.
    Siege,
    /// Struck first, and again soon after each time.
    Ambush,
    /// Long stalked, and as like as not nothing comes.
    Hunt,
    /// Hardly let down at all.
    Onslaught,
}

const MANNERS: [Manner; 4] = [Manner::Siege, Manner::Ambush, Manner::Hunt, Manner::Onslaught];

/// How many phrases each act of a wave takes, the least and the most, and
/// how likely its strike does not come.
struct Wave {
    stalk: (i32, i32),
    press: (i32, i32),
    lean: (i32, i32),
    strike: (i32, i32),
    withheld: f32,
}

impl Manner {
    fn name(self) -> &'static str {
        match self {
            Manner::Siege => "siege",
            Manner::Ambush => "ambush",
            Manner::Hunt => "hunt",
            Manner::Onslaught => "onslaught",
        }
    }

    fn wave(self) -> Wave {
        match self {
            Manner::Siege => Wave { stalk: (0, 1), press: (2, 3), lean: (1, 2), strike: (1, 1), withheld: 0.1 },
            Manner::Ambush => Wave { stalk: (0, 1), press: (1, 1), lean: (1, 1), strike: (1, 2), withheld: 0.15 },
            Manner::Hunt => Wave { stalk: (1, 2), press: (1, 2), lean: (1, 1), strike: (1, 1), withheld: 0.4 },
            Manner::Onslaught => Wave { stalk: (0, 0), press: (1, 2), lean: (1, 1), strike: (1, 2), withheld: 0.0 },
        }
    }

    /// Whether it strikes before anything else.
    fn strikes_first(self) -> bool {
        matches!(self, Manner::Ambush | Manner::Onslaught)
    }
}

/// How it ends: one stroke; the last bar's strokes hammered home first; or
/// a stroke and the drum tolling after it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ending {
    Cut,
    Hammer,
    Toll,
}

const ENDINGS: [Ending; 3] = [Ending::Cut, Ending::Hammer, Ending::Toll];

impl Ending {
    fn name(self) -> &'static str {
        match self {
            Ending::Cut => "one stroke",
            Ending::Hammer => "a hammering",
            Ending::Toll => "the drum tolling",
        }
    }
}

/// Four bars of a fight.
struct Phrase {
    act: Act,
    /// Degrees the tune's opening bar is said up by.
    up: i32,
    /// Its tension at its first bar line and at its last, 0 to 1.
    tension: (f32, f32),
    /// What its last bar is left to, where the band stops for it.
    gap: Option<Gap>,
    /// Whether it lands out of a gap.
    lands: bool,
    /// The root of each bar's chord; none, where the tune's own go.
    roots: Option<[i32; 4]>,
}

struct Form {
    bones: Bones,
    phrases: Vec<Phrase>,
    tune: Tune,
    /// The drums' count, eighths: across every bar line of the dance.
    cross: u32,
    ending: Ending,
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
    /// Whether the pedal sounds in `bar`: under everything but the tune.
    fn pedal(&self, bar: u32) -> bool {
        self.phrase(bar).act != Act::Tune
    }
    /// The eighth of its phrase `bar`'s eighth `e` is.
    fn count(&self, bar: u32, e: u32) -> u32 {
        bar % BARS * self.bones.groove.eighths() + e
    }
}

/// The roots each act stands on, over the pedal, a bar each: a press on
/// home, and on its way off it where it is a wave's last; a lean never on it.
struct Rows {
    press: [i32; 4],
    closer: [i32; 4],
    lean: [i32; 4],
    strike: [i32; 4],
}

/// A fight's phrases, about `n` of them: waves of `manner`'s acts, each
/// higher than the last, until there is room for one more and the tune, and
/// then those.
fn plan(manner: Manner, n: usize, rows: &Rows, rng: &mut Rng) -> Vec<Phrase> {
    let still = Some([0; 4]);
    let mut phrases: Vec<Phrase> = Vec::new();
    let mut kind: Option<Gap> = None;
    let mut stalked: Option<Stalk> = None;
    let wave = manner.wave();
    // The last wave, the tune and the strike after it.
    let close = 6;
    let mut lands = false;
    if manner.strikes_first() {
        phrases.push(Phrase { act: Act::Strike, up: 0, tension: (0.9, 0.55), gap: None, lands: true, roots: Some(rows.strike) });
    }
    let mut last = false;
    while !last {
        last = phrases.len() + close >= n;
        let through = (phrases.len() as f32 / n as f32).min(1.0);
        let peak = 0.78 + 0.22 * through;
        let mut stalks = rng.range(wave.stalk.0, wave.stalk.1);
        if phrases.is_empty() || (lands && stalks == 0) {
            stalks = stalks.max(1);
        }
        for _ in 0..stalks {
            let weights: [f32; 3] = std::array::from_fn(|k| if Some(STALKS[k]) == stalked { 0.0 } else { [3.0, 2.0, 2.0][k] });
            let stalk = STALKS[rng.weighted(&weights)];
            let low = 0.02 + 0.12 * rng.f32() + 0.1 * through;
            phrases.push(Phrase { act: Act::Stalk(stalk), up: 0, tension: (low, low + 0.14), gap: None, lands: false, roots: still });
            stalked = Some(stalk);
        }
        let presses = rng.range(wave.press.0, wave.press.1);
        let (from, to) = (0.3 + 0.1 * through, peak - 0.18);
        for k in 0..presses {
            let at = |k: i32| from + (to - from) * k as f32 / presses as f32;
            phrases.push(Phrase { act: Act::Press, up: [0, 2, 4][k as usize % 3], tension: (at(k), at(k + 1)), gap: None, lands: false, roots: Some(if k + 1 == presses { rows.closer } else { rows.press }) });
        }
        let leans = rng.range(wave.lean.0, wave.lean.1);
        let weights: [f32; 3] = std::array::from_fn(|k| if Some(GAPS[k]) == kind { 0.0 } else { [2.0, 2.0, 1.5][k] });
        let gap = GAPS[rng.weighted(&weights)];
        kind = Some(gap);
        for k in 0..leans {
            let at = |k: i32| to + (peak - to) * k as f32 / leans as f32;
            phrases.push(Phrase { act: Act::Lean, up: 0, tension: (at(k), at(k + 1)), gap: (k + 1 == leans).then_some(gap), lands: false, roots: Some(rows.lean) });
        }
        if last {
            break;
        }
        // Withheld, the next wave stalks where the strike was due.
        lands = rng.chance(wave.withheld);
        if lands {
            continue;
        }
        let strikes = rng.range(wave.strike.0, wave.strike.1);
        for k in 0..strikes {
            let at = |k: i32| peak - 0.22 * k as f32 / strikes as f32;
            phrases.push(Phrase { act: Act::Strike, up: if k > 0 { 2 } else { 0 }, tension: (at(k), at(k + 1)), gap: None, lands: k == 0, roots: Some(rows.strike) });
        }
    }
    phrases.push(Phrase { act: Act::Tune, up: 0, tension: (1.0, 0.92), gap: None, lands: true, roots: None });
    phrases.push(Phrase { act: Act::Tune, up: 0, tension: (0.92, 0.85), gap: None, lands: false, roots: None });
    phrases.push(Phrase { act: Act::Strike, up: 2, tension: (0.9, 1.0), gap: None, lands: true, roots: Some(rows.strike) });
    phrases
}

/// The chord on `root` in `mode`: the mode's own, but a semitone over home
/// in a mode that has a whole tone there.
fn chord_on(root: i32, mode: Mode) -> Chord {
    Chord { root, size: 3, alter: if root == 1 && mode != Mode::Hijaz { FLAT } else { DIATONIC } }
}

/// The chords and what of the tune goes over them: its opening bar and an
/// answer to it by turns where the fight presses, every bar where it
/// strikes, and the whole of it on its own row.
fn tuned(bones: &Bones, phrases: &[Phrase], meter: &Meter) -> Tune {
    let (mut chords, mut bars, mut shifts) = (Vec::new(), Vec::new(), Vec::new());
    let known = &bones.kolena[0];
    let [first, second] = known.theme.bars(meter);
    let mut asked = false;
    for p in phrases {
        let row: Vec<Chord> = match p.roots {
            Some(roots) => roots.iter().map(|r| chord_on(*r, bones.key.mode)).collect(),
            None => (0..BARS as usize).map(|k| known.again[asked as usize].chord(k, 3)).collect(),
        };
        match p.act {
            Act::Press => bars.extend([first.clone(), Vec::new(), first.clone(), second.clone()]),
            Act::Strike => bars.extend([first.clone(), second.clone(), first.clone(), melody::ending(&second, 0)]),
            Act::Tune => {
                let closed = asked;
                bars.extend(melody::phrase(&known.theme, meter, bones.form, tune::open_tone(row[1]), if closed { 0 } else { tune::open_tone(row[3]) }));
                asked = true;
            }
            Act::Stalk(_) | Act::Lean => bars.extend(vec![Vec::new(); BARS as usize]),
        }
        chords.extend(row);
        shifts.extend([p.up; BARS as usize]);
    }
    Tune { chords, bars, shifts }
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
    let tempo = bones.tempo(FOUGHT);
    let meter = bones.groove.meter();
    let eighths = meter.eighths();

    let manner = MANNERS[skeleton.weighted(&liked(params, [2.0, 2.0, 2.0, 2.0], MANNERS.map(Manner::name)))];
    let n = (skeleton.range(LASTS_S.0, LASTS_S.1) as f32 / bones.phrase_s(tempo)).round() as usize;
    // The flat second goes on to the seventh and never straight home
    // (`schema::HORO`).
    let rows = Rows {
        press: [[0, 0, 0, 0], [0, 0, 0, 6]][skeleton.below(2)],
        closer: [[0, 0, 3, 6], [0, 6, 0, 6], [0, 0, 1, 6]][skeleton.below(3)],
        lean: [[1, 1, 1, 6], [3, 3, 1, 6], [1, 1, 6, 6]][skeleton.below(3)],
        strike: [[0, 0, 1, 6], [0, 0, 0, 0], [0, 3, 1, 6]][skeleton.below(3)],
    };
    let phrases = plan(manner, n.max(9), &rows, &mut skeleton);
    let tune = tuned(&bones, &phrases, &meter);
    // Never a count the dance's bar is whole in, or the two would agree.
    let counts: Vec<u32> = [3, 4].into_iter().filter(|c| eighths % c != 0).collect();
    let cross = counts[skeleton.below(counts.len())];
    let ending = ENDINGS[skeleton.weighted(&[3.0, 2.0, 2.0])];

    // The strings that hold the pedal are the band's own, and play the low
    // figure over the bass.
    let low = band.program(Part::Drone, &[CELLO, CONTRABASS], CONTRABASS);
    let drum = |name, program, channel, (low, high), pan, level| Instrument { name, program, channel, role: Role::Percussion, low, high, reverb: 45, pan, level };
    let instruments = vec![
        Instrument { name: "bass", program: band.program(Part::Bass, &[], FINGER_BASS), channel: CH_BASS, role: Role::Pluck, low: 36, high: 60, reverb: 15, pan: 0, level: 1.0 },
        Instrument { name: "low strings", program: low, channel: CH_LOW, role: Role::Pluck, low: 45, high: 67, reverb: 35, pan: -20, level: 4.0 },
        Instrument { name: "lead", program: bones.lead, channel: CH_LEAD, role: Role::Melody, low: 58, high: 92, reverb: 45, pan: 0, level: 3.0 },
        Instrument { name: "trombones", program: band.program(Part::Trombone, &[], TROMBONE), channel: CH_TROMBONE, role: Role::Pluck, low: GROWL.0, high: GROWL.1, reverb: 35, pan: 22, level: 4.0 },
        Instrument { name: "the pedal", program: low, channel: CH_PEDAL, role: Role::Drone, low: 28, high: 60, reverb: 50, pan: 0, level: 1.0 },
        Instrument { name: "tuba", program: band.program(Part::Tuba, &[], TUBA), channel: CH_TUBA, role: Role::Pluck, low: 28, high: 45, reverb: 25, pan: 10, level: 3.0 },
        Instrument { name: "strings, trembling", program: TREMOLO, channel: CH_STRINGS, role: Role::Sustain, low: 55, high: 84, reverb: 70, pan: -34, level: -3.0 },
        drum("taiko", TAIKO, CH_TAIKO, (LOW_HEAD, HIGH_HEAD), -10, 3.0),
        drum("toms", TOMS, CH_TOMS, (FALL[2], FALL[0]), 16, -2.0),
        drum("concert drum and cymbal", ORCHESTRA_KIT, CH_KIT, (CONCERT_DRUM, CYMBAL), 0, 1.0),
        Instrument { name: "kettledrums", program: TIMPANI, channel: CH_TIMPANI, role: Role::Pluck, low: 40, high: 55, reverb: 55, pan: 14, level: 0.0 },
        Instrument { name: "horns", program: band.program(Part::Horn, &[], FRENCH_HORN), channel: CH_HORN, role: Role::Sustain, low: 48, high: 68, reverb: 50, pan: -26, level: -3.0 },
    ];
    let mut score = Score::new(bones.key, meter, tempo, instruments, ROOM_S);
    score.lead = Some(CH_LEAD);
    score.feeling = Some(&DREAD);
    score.story = manner.name();
    score.played_by(band, &[(CH_BASS, Part::Bass), (CH_LEAD, Part::Lead), (CH_TROMBONE, Part::Trombone), (CH_TUBA, Part::Tuba), (CH_HORN, Part::Horn)]);
    score.harmony = tune.chords.clone();
    let bar = score.bar();
    let form = Form { reach: DREAD.reach(&mut rng.fork(2)), bones, phrases, tune, cross, ending, bar };
    score.summary = said(&form, manner);
    score.leans = leans(&form);
    sections(&mut score, &form);

    pedal(&mut score, &form);
    figure(&mut score, &form, &mut rng.fork(3));
    growl(&mut score, &form, &mut rng.fork(4));
    held(&mut score, &form, &mut rng.fork(5));
    lead(&mut score, &form, &mut rng.fork(6));
    drums(&mut score, &form, &mut rng.fork(7));
    kettledrums(&mut score, &form, &mut rng.fork(8));
    let first = form.bones.groove.groups[0] as u32 * E;
    for (i, p) in form.phrases.iter().enumerate() {
        let keep: &[u8] = match p.gap {
            None => continue,
            Some(Gap::Silence) => &[],
            Some(Gap::Roll) => &[CH_TIMPANI, CH_TAIKO],
            Some(Gap::Cry) => &[CH_LEAD, CH_PEDAL],
        };
        score.hush((i as u32 + 1) * BARS - 1, first, keep);
    }
    form.reach.strike(&mut score, |tick| form.tension(tick / bar));
    score.mark_phrases(0, form.bars());
    end(&mut score, &form, &mut rng.fork(9));
    score.finish();
    (score, form)
}

/// The fight as it says itself.
fn said(form: &Form, manner: Manner) -> String {
    let gaps: Vec<&str> = form.phrases.iter().filter_map(|p| p.gap.map(Gap::name)).collect();
    // A wave ends where the band stops; its strike comes or it does not.
    let withheld = form.phrases.windows(2).filter(|w| w[0].gap.is_some() && !w[1].lands).count();
    let withheld = match withheld {
        0 => String::new(),
        1 => ", one strike that never comes".to_string(),
        n => format!(", {n} strikes that never come"),
    };
    format!(
        "{} on the {}: {} waves, each stopped on {}{withheld}; the drums in {} across the dance; the {}'s tune whole once; ends on {}",
        manner.name(),
        form.bones.groove.name,
        gaps.len(),
        gaps.join(", "),
        if form.cross == 3 { "threes" } else { "fours" },
        instrument(form.bones.lead),
        form.ending.name(),
    )
}

/// The bars the chord is not home's over the pedal, as the ticks each run
/// of them lasts.
fn leans(form: &Form) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for b in (0..form.bars()).filter(|b| form.pedal(*b) && form.chord(*b).root != 0) {
        let (from, to) = (b * form.bar, (b + 1) * form.bar);
        match out.last_mut() {
            Some(l) if l.1 == from => l.1 = to,
            _ => out.push((from, to)),
        }
    }
    out
}

/// The sections, named for the act, the level going with the tension: a
/// half-phrase at a time, and bar by bar where it leans.
fn sections(score: &mut Score, form: &Form) {
    let mut b = 0;
    while b < form.bars() {
        let act = form.phrase(b).act;
        let n = if act == Act::Lean { 1 } else { BARS / 2 };
        let tension = (b..b + n).map(|b| form.tension(b)).sum::<f32>() / n as f32;
        let name = match act {
            Act::Stalk(Stalk::Pulse) => "stalking, the low figure",
            Act::Stalk(Stalk::Heart) => "stalking, the drum",
            Act::Stalk(Stalk::Cry) => "stalking, a cry",
            Act::Press => "pressing",
            Act::Lean => "leaning",
            Act::Strike => "striking",
            Act::Tune => "the tune",
        };
        score.sections.push(Section { name, start: b * form.bar, end: (b + n) * form.bar, trim: form.reach.level(tension), level: None, rings: false });
        b += n;
    }
}

/// The tonic held low in two octaves under everything but the tune, one
/// note each till the tune takes it away.
fn pedal(score: &mut Score, form: &Form) {
    for b in (0..form.bars()).filter(|b| form.pedal(*b)) {
        for octave in [2, 3] {
            score.hold(Note { start: b * form.bar, len: form.bar, pitch: score.key.pitch(0, octave), vel: 60, channel: CH_PEDAL });
        }
    }
}

/// The low figure: the bass, and the low strings an octave over it once it
/// presses, on the tonic whatever the chord, in the rhythm of the tune's
/// opening bar and as it closes in on every eighth, the figure's own struck
/// hard and the rest pressed; at the most, sixteenths through the last
/// group. A phrase's variant bar slips to the neighbour and back before its
/// last group, its cadence climbs through it. Under the tune it moves with
/// the chords, on the dance's groups. Nothing of it where the drum or the
/// lead stalks alone.
fn figure(score: &mut Score, form: &Form, rng: &mut Rng) {
    let groove = form.bones.groove;
    let eighths = groove.eighths();
    let strong = score.meter.strong_eighths();
    let last_group = *strong.last().unwrap();
    let feet: Vec<u32> = form.bones.kolena[0].theme.feet[0].iter().map(|(onset, _)| *onset).collect();
    // The neighbour a semitone over home where the mode has one, else the
    // tone under it.
    let neighbour = if form.bones.key.mode == Mode::Hijaz { 1 } else { -1 };
    for b in 0..form.bars() {
        let p = form.phrase(b);
        let tension = form.tension(b);
        let bar = b * form.bar;
        let key = score.key_at(bar);
        let role = variation::role(b);
        if p.act == Act::Tune {
            let chord = form.chord(b);
            let root = at_degree(&key, chord, chord.root, 38, 50, 43);
            let fifth = at_degree(&key, chord, chord.root + 4, 36, 55, if root >= 44 { root - 5 } else { root + 7 });
            for e in 0..eighths {
                let group = strong.iter().position(|s| *s == e);
                let pitch = if group.is_some_and(|g| g % 2 == 1) || (role == Bar::Cadence && e > last_group) { fifth } else { root };
                for (channel, up) in [(CH_BASS, 0), (CH_LOW, 12)] {
                    score.add(Note { start: bar + e * E, len: E * 2 / 3, pitch: pitch + up, vel: vel(if group.is_some() { 4 } else { -10 }, rng), channel });
                }
            }
            continue;
        }
        if matches!(p.act, Act::Stalk(Stalk::Heart | Stalk::Cry)) {
            continue;
        }
        let root = nearest_tonic(&key, 36, 50);
        let home = key.absolute_degree(root).unwrap();
        let bare = matches!(p.act, Act::Stalk(_));
        let doubled = tension >= 0.75;
        for e in 0..eighths {
            let struck = feet.contains(&e) || e == 0;
            // A thing that stalks waits a bar in two.
            if (!struck && tension < 0.45) || (bare && b % 2 == 1 && e != last_group) {
                continue;
            }
            let weak = !score.meter.strong(e);
            let degree = match role {
                Bar::Variant if weak && e + 1 == last_group => neighbour,
                Bar::Cadence if weak && e > last_group => (e - last_group) as i32,
                _ => 0,
            };
            let pitch = key.pitch(home + degree, 4);
            let accent = if struck { if e == 0 { 6 } else { 0 } } else { -12 };
            for (channel, up) in [(CH_BASS, 0), (CH_LOW, 12)] {
                if channel == CH_LOW && tension < 0.35 {
                    continue;
                }
                if doubled && e >= last_group {
                    for half in 0..2 {
                        score.add(Note { start: bar + e * E + half * E / 2, len: E / 2 - 20, pitch: pitch + up, vel: vel(accent - 6 * half as i32, rng), channel });
                    }
                } else {
                    score.add(Note { start: bar + e * E, len: E * 2 / 3, pitch: pitch + up, vel: vel(accent, rng), channel });
                }
            }
        }
    }
}

/// The low brass: the trombones muttering the tune's opening bar and in the
/// strikes shouting it, the tuba on the drums' count under them; where the
/// harmony leans, both on its root, struck closer together and harder bar by
/// bar; under the tune the trombones on it too, an octave and more down, and
/// the tuba on the dance's own strokes.
fn growl(score: &mut Score, form: &Form, rng: &mut Rng) {
    let groove = form.bones.groove;
    let eighths = groove.eighths();
    for b in 0..form.bars() {
        let p = form.phrase(b);
        let bar = b * form.bar;
        let key = score.key_at(bar);
        let chord = form.chord(b);
        let low = at_degree(&key, chord, chord.root, 28, 45, 34);
        match p.act {
            Act::Stalk(_) => {}
            Act::Press | Act::Strike | Act::Tune => {
                let accent = if p.act == Act::Press { -4 } else { 6 };
                for (start, len, pitch) in form.tune.bar(score, b, GROWL.0, GROWL.1, false) {
                    let held = if len >= 3 * E { 2 * E } else { len * 2 / 3 };
                    score.add(Note { start, len: held, pitch, vel: vel(accent + if score.strong(start) { 2 } else { -4 }, rng), channel: CH_TROMBONE });
                }
                for e in 0..eighths {
                    let struck = match p.act {
                        Act::Tune => match variation::role(b) {
                            Bar::Variant => e == 0,
                            Bar::Cadence => score.meter.strong(e),
                            _ => groove.dum.contains(&e),
                        },
                        Act::Strike => form.count(b, e) % form.cross == 0,
                        _ => form.count(b, e) % (2 * form.cross) == 0,
                    };
                    if struck {
                        score.add(Note { start: bar + e * E, len: E, pitch: low, vel: vel(accent, rng), channel: CH_TUBA });
                    }
                }
            }
            Act::Lean => {
                let k = b % BARS;
                let root = at_degree(&key, chord, chord.root, GROWL.0, GROWL.0 + 12, 48);
                let every = match k {
                    0 => eighths,
                    1 => form.cross,
                    2 => 2,
                    _ => 1,
                };
                for e in (0..eighths).step_by(every as usize) {
                    let accent = -10 + 6 * k as i32;
                    score.add(Note { start: bar + e * E, len: (every * E).min(3 * E) * 2 / 3, pitch: root, vel: vel(accent, rng), channel: CH_TROMBONE });
                    if e == 0 || k == 2 {
                        score.add(Note { start: bar + e * E, len: E, pitch: low, vel: vel(accent - 2, rng), channel: CH_TUBA });
                    }
                }
            }
        }
    }
}

/// What is held over the low figure: the trembling strings, on one tone of
/// the chord and the next up each time it presses, then on the leaning
/// chords' roots at the top; and the horns, the leaning chord whole, breathed
/// into harder every bar, the root and fifth of what a strike stands on, and
/// the tune's own chords.
fn held(score: &mut Score, form: &Form, rng: &mut Rng) {
    for b in 0..form.bars() {
        let p = form.phrase(b);
        let bar = b * form.bar;
        let key = score.key_at(bar);
        let chord = form.chord(b);
        let k = (b % BARS) as i32;
        let long = form.bar - E / 8;
        match p.act {
            Act::Stalk(_) => {}
            Act::Press => {
                let up = p.up as u8 * 2;
                let tone = tune::nearest_chord_tone(&key, chord, 62 + up, 57, 82);
                score.add(Note { start: bar, len: long, pitch: tone, vel: vel(-22 + 3 * k, rng), channel: CH_STRINGS });
            }
            Act::Lean => {
                for tone in [at_degree(&key, chord, chord.root, 72, 84, 76 + 2 * k as u8), at_degree(&key, chord, chord.root + 4, 60, 72, 66)] {
                    score.add(Note { start: bar, len: long, pitch: tone, vel: vel(-12 + 5 * k, rng), channel: CH_STRINGS });
                }
                for tone in chord.pitches_within(&key, 55, 67).into_iter().take(3) {
                    score.add(Note { start: bar, len: long, pitch: tone, vel: vel(-14 + 8 * k, rng), channel: CH_HORN });
                }
            }
            Act::Strike => {
                for degree in [chord.root, chord.root + 4] {
                    score.hold(Note { start: bar, len: form.bar, pitch: at_degree(&key, chord, degree, 55, 67, 60), vel: vel(-4, rng), channel: CH_HORN });
                }
            }
            Act::Tune => {
                for tone in chord.pitches_within(&key, 53, 66).into_iter().take(3) {
                    score.add(Note { start: bar, len: long, pitch: tone, vel: vel(-6, rng), channel: CH_HORN });
                }
            }
        }
    }
}

/// The lead: silent through most of a fight. One long tone, the fifth and
/// then the third under it, where it is what stalks; a cry over the leaning
/// chords, moving as little as they let it and breathed into harder every
/// bar; the tune's opening bar over
/// the strikes a phrase after the trombones have it, or from the first in a
/// strike on its own; and the tune.
fn lead(score: &mut Score, form: &Form, rng: &mut Rng) {
    let (lo, hi) = TUNE;
    let home = tune::home_tonic(&score.key, lo, hi);
    let mut line: Vec<(Placed, i32)> = Vec::new();
    let mut struck = false;
    for (i, p) in form.phrases.iter().enumerate() {
        let a = i as u32 * BARS;
        let key = score.key_at(a * form.bar);
        let on = key.absolute_degree(home).unwrap();
        match p.act {
            Act::Stalk(Stalk::Cry) => {
                line.push(((a * form.bar, 2 * form.bar - E, key.pitch(on + 4, 4)), -8));
                line.push((((a + 2) * form.bar, form.bar + E, key.pitch(on + 2, 4)), -12));
            }
            Act::Lean => {
                let mut cry = key.pitch(on + 7, 4).min(hi - 2) + 1;
                for k in 0..BARS {
                    let start = (a + k) * form.bar;
                    cry = tune::nearest_chord_tone(&score.key_at(start), form.chord(a + k), cry, lo, hi);
                    line.push(((start, form.bar - E / 2, cry), -10 + 6 * k as i32));
                }
            }
            Act::Strike if struck || !p.lands => line.extend(form.tune.run(score, a, a + BARS, lo, hi, false).into_iter().map(|n| (n, 0))),
            Act::Tune => line.extend(form.tune.run(score, a, a + BARS, lo, hi, false).into_iter().map(|n| (n, 6))),
            _ => {}
        }
        struck |= p.act == Act::Strike;
    }
    let mut placed: Vec<Placed> = line.iter().map(|(n, _)| *n).collect();
    form.tune.repair(score, &mut placed, lo, hi);
    for ((start, len, pitch), (_, accent)) in placed.into_iter().zip(line) {
        let held = if len >= 3 * E { len - E / 4 } else { len - E / 2 };
        let accent = accent + if score.strong(start) { 2 } else { -4 };
        score.add(Note { start, len: held, pitch, vel: vel(accent, rng), channel: CH_LEAD });
    }
}

/// The drums, on their own count across the dance's bar: the taiko on
/// every second stroke of it as the fight closes in and on every one, its
/// heads by turns, where it is near; the toms running between once it is,
/// falling from high to low within each count, sixteenths at the most; the
/// concert drum with the cymbal where a strike lands, and the drum again
/// under each half of one. Stalking, the taiko's two strokes are a heart's.
/// Under the tune the drums come over to the dance's step, its variant bar
/// leaving the long group open and its cadence rolling into the next.
fn drums(score: &mut Score, form: &Form, rng: &mut Rng) {
    let groove = form.bones.groove;
    let eighths = groove.eighths();
    let second_group = groove.groups[0] as u32;
    for b in 0..form.bars() {
        let p = form.phrase(b);
        let tension = form.tension(b);
        let bar = b * form.bar;
        let k = b % BARS;
        let role = variation::role(b);
        let hit = |score: &mut Score, channel: u8, at: u32, pitch: u8, accent: i32, rng: &mut Rng| score.add(Note { start: bar + at, len: E - 20, pitch, vel: vel(accent, rng), channel });
        if let Act::Stalk(stalk) = p.act {
            match stalk {
                Stalk::Heart => {
                    hit(score, CH_TAIKO, 0, LOW_HEAD, 0, rng);
                    hit(score, CH_TAIKO, E, LOW_HEAD, -10, rng);
                    if role == Bar::Cadence {
                        hit(score, CH_TAIKO, second_group * E, HIGH_HEAD, -8, rng);
                    }
                }
                Stalk::Pulse | Stalk::Cry if k % 2 == 0 => hit(score, CH_TAIKO, 0, LOW_HEAD, -12, rng),
                _ => {}
            }
            continue;
        }
        if k == 0 && p.lands {
            hit(score, CH_KIT, 0, CYMBAL, 6, rng);
            hit(score, CH_KIT, 0, CONCERT_DRUM, 12, rng);
        } else if k % 2 == 0 && matches!(p.act, Act::Strike | Act::Tune) {
            hit(score, CH_KIT, 0, CONCERT_DRUM, 2, rng);
        }
        if p.act == Act::Tune {
            let last_group = eighths - *groove.groups.last().unwrap() as u32;
            for e in 0..eighths {
                let low = groove.dum.contains(&e);
                if low || score.meter.strong(e) {
                    if !(role == Bar::Variant && low && e > 0) {
                        hit(score, CH_TAIKO, e * E, if low { LOW_HEAD } else { HIGH_HEAD }, if e == 0 { 8 } else if low { 2 } else { -4 }, rng);
                    }
                } else if role != Bar::Variant || e > last_group {
                    // Falling, and rising again a bar in two.
                    let at = (e % 3) as usize;
                    hit(score, CH_TOMS, e * E, FALL[if k == 2 { 2 - at } else { at }], -10, rng);
                }
            }
            if role == Bar::Cadence {
                variation::roll(score, CH_TAIKO, HIGH_HEAD, bar + last_group * E + E / 2, 2 * (eighths - last_group) - 1, |x| vel(-14 + (14.0 * x) as i32, rng));
            }
            continue;
        }
        for e in 0..eighths {
            let count = form.count(b, e);
            // Which stroke of the count, by turns.
            let turn = count / form.cross % 2;
            if count % form.cross == 0 && (tension >= 0.5 || turn == 0) {
                hit(score, CH_TAIKO, e * E, if turn == 0 { LOW_HEAD } else { HIGH_HEAD }, if count == 0 { 8 } else if turn == 0 { 2 } else { -4 }, rng);
                continue;
            }
            // The phrase's variant bar leaves the first run out.
            if tension < 0.5 || (role == Bar::Variant && e < form.cross) {
                continue;
            }
            let tom = FALL[((count % form.cross) as usize).min(FALL.len() - 1)];
            hit(score, CH_TOMS, e * E, tom, -10, rng);
            if tension >= 0.7 {
                hit(score, CH_TOMS, e * E + E / 2, tom, -18, rng);
            }
        }
    }
}

/// The kettledrums: home and its fifth by turns, on the first of each half
/// of a press till it is near, and then on the count the taiko does not keep,
/// so the two pull apart; on every group of a strike's bars by turns; and under a lean
/// a roll on home, a stroke an eighth at first and two at the last, growing
/// all the way into the strike.
fn kettledrums(score: &mut Score, form: &Form, rng: &mut Rng) {
    let key = score.key;
    let eighths = score.meter.eighths();
    let strong = score.meter.strong_eighths();
    let home = nearest_tonic(&key, 40, 55);
    let tonic = Chord::triad(0);
    let fifth = at_degree(&key, tonic, 4, 40, 55, home);
    for b in 0..form.bars() {
        let p = form.phrase(b);
        let bar = b * form.bar;
        let k = b % BARS;
        let still = form.chord(b).root == 0;
        match p.act {
            // The other count, threes to the taiko's fours or fours to its
            // threes.
            Act::Press if form.tension(b) >= 0.5 => {
                for e in (0..eighths).filter(|e| form.count(b, *e) % (7 - form.cross) == 0) {
                    let turn = form.count(b, e) / (7 - form.cross) % 2;
                    score.add(Note { start: bar + e * E, len: E, pitch: if turn == 1 && still { fifth } else { home }, vel: vel(-4 - 4 * turn as i32, rng), channel: CH_TIMPANI });
                }
            }
            Act::Press if k % 2 == 0 => score.add(Note { start: bar, len: 2 * E, pitch: if k == 2 && still { fifth } else { home }, vel: vel(-6, rng), channel: CH_TIMPANI }),
            Act::Strike => {
                for (g, e) in strong.iter().enumerate().filter(|(g, _)| *g == 0 || (g + k as usize) % 2 == 0) {
                    score.add(Note { start: bar + e * E, len: E, pitch: if g % 2 == 1 && still { fifth } else { home }, vel: vel(if g == 0 { 6 } else { -2 }, rng), channel: CH_TIMPANI });
                }
            }
            Act::Lean => {
                let to = form.bar * (k + 1);
                let mut at = k * form.bar;
                while at < to {
                    let x = at as f32 / (BARS * form.bar) as f32;
                    let step = if x < 0.4 { E } else { E / 2 };
                    score.add(Note { start: bar + at - k * form.bar, len: step - 10, pitch: home, vel: vel(-34 + (40.0 * x) as i32, rng), channel: CH_TIMPANI });
                    at += step;
                }
            }
            _ => {}
        }
    }
}

/// The ending: everyone on the tonic, once; after the last bar's strokes
/// hammered on every group twice through; or with the taiko tolling on for
/// two bars before the drums close it.
fn end(score: &mut Score, form: &Form, rng: &mut Rng) {
    let bar = form.bar;
    let mut at = form.bars();
    let tonic = Chord::triad(0);
    let trim = form.reach.level(1.0);
    let strong = score.meter.strong_eighths();
    score.mark_coda(at);
    match form.ending {
        Ending::Cut => {}
        Ending::Hammer => {
            score.sections.push(Section { name: "hammering", start: at * bar, end: (at + 1) * bar, trim, level: None, rings: false });
            score.harmony.push(tonic);
            for (g, e) in strong.iter().enumerate() {
                stroke(score, at * bar + e * E, E * 2 / 3, g as i32 * 2 - 4, false, rng);
            }
            at += 1;
        }
        Ending::Toll => {
            score.sections.push(Section { name: "tolling", start: at * bar, end: (at + 2) * bar, trim, level: None, rings: false });
            score.harmony.extend([tonic; 2]);
            stroke(score, at * bar, E, 8, true, rng);
            for k in 0..2 {
                for e in &strong[..2] {
                    score.add(Note { start: (at + k) * bar + e * E, len: 2 * E, pitch: LOW_HEAD, vel: vel(if *e == 0 { 4 } else { -8 } - 6 * k as i32, rng), channel: CH_TAIKO });
                }
            }
            at += 2;
        }
    }
    score.sections.push(Section { name: "end", start: at * bar, end: (at + RING_BARS) * bar, trim, level: None, rings: true });
    score.harmony.extend([tonic; RING_BARS as usize]);
    stroke(score, at * bar, bar - E / 4, 10, true, rng);
}

/// Everyone's one stroke on the tonic at `at`, held `len`, the cymbal with
/// it where it `crashes`.
fn stroke(score: &mut Score, at: u32, len: u32, accent: i32, crashes: bool, rng: &mut Rng) {
    let key: Key = score.key;
    let tonic = Chord::triad(0);
    let home = tune::home_tonic(&key, TUNE.0, TUNE.1);
    let mut add = |score: &mut Score, channel: u8, pitch: u8, len: u32, under: i32| score.add(Note { start: at, len, pitch, vel: vel(accent - under, rng), channel });
    add(score, CH_LEAD, home, len, 6);
    let low = nearest_tonic(&key, 36, 50);
    add(score, CH_BASS, low, len.min(2 * E), 0);
    add(score, CH_LOW, low + 12, len.min(2 * E), 0);
    add(score, CH_TUBA, nearest_tonic(&key, 28, 45), len, 0);
    add(score, CH_TIMPANI, nearest_tonic(&key, 40, 55), len.min(2 * E), 0);
    for p in tonic.pitches_within(&key, 45, 65).into_iter().take(3) {
        add(score, CH_TROMBONE, p, len, 0);
    }
    for p in tonic.pitches_within(&key, 51, 63).into_iter().take(2) {
        add(score, CH_HORN, p, len, 4);
    }
    add(score, CH_TAIKO, LOW_HEAD, 2 * E, 0);
    add(score, CH_KIT, CONCERT_DRUM, 2 * E, 0);
    if crashes {
        add(score, CH_KIT, CYMBAL, 2 * E, 4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pieces::Setting;

    fn play(seed: u64) -> (Score, Form) {
        compose(&Params { setting: Setting::Combat, ..Params::of(crate::pieces::find("folk-dance").unwrap(), seed) })
    }

    /// Every wave ends on a stop, and what is struck or sung whole after one
    /// lands on home; the tune is heard whole once, near the end, with the
    /// pedal gone from under it; and the pedal is under all the rest.
    #[test]
    fn a_fight_comes_in_waves_and_sings_once() {
        for seed in 0..48 {
            let (score, form) = play(seed);
            let acts: Vec<Act> = form.phrases.iter().map(|p| p.act).collect();
            let n = acts.len();
            assert_eq!(acts.iter().filter(|a| **a == Act::Tune).count(), 2, "seed {seed}");
            assert_eq!(&acts[n - 4..], &[Act::Lean, Act::Tune, Act::Tune, Act::Strike], "seed {seed}");
            for (i, w) in form.phrases.windows(2).enumerate() {
                assert_eq!(w[0].gap.is_some(), w[0].act == Act::Lean && w[1].act != Act::Lean, "seed {seed} phrase {i}");
                if w[0].gap.is_some() {
                    assert_eq!(form.chord((i as u32 + 1) * BARS).root, 0, "seed {seed}: no home after phrase {i}");
                }
            }
            for b in 0..form.bars() {
                let at = b * form.bar + 1;
                let sounds = score.notes.iter().any(|n| n.channel == CH_PEDAL && n.start <= at && at < n.end());
                assert_eq!(sounds, form.pedal(b), "seed {seed} bar {b}");
            }
        }
    }

    /// The drums' count is never the bar's own, and the seeds take every
    /// manner, stop and ending, and some of them withhold a strike.
    #[test]
    fn the_fights_are_their_own() {
        let plays: Vec<(Score, Form)> = (0..96).map(play).collect();
        assert!(plays.iter().all(|(s, f)| s.meter.eighths() % f.cross != 0));
        let says = |name: &str| plays.iter().any(|(s, _)| s.summary.contains(name));
        assert!(MANNERS.map(Manner::name).into_iter().chain(GAPS.map(Gap::name)).chain(ENDINGS.map(Ending::name)).chain(["never comes", "threes", "fours"]).all(says));
    }
}
