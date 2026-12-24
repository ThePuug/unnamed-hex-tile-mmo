//! A throat and a mouth. The throat's pulses and the air that goes by them
//! run through one mouth whose resonances move from sound to sound without
//! a break, which is what makes sounds a word; a hiss is made past the
//! mouth and laid over it.
//!
//! What a mouth does is worked out a millisecond at a time (`Frame`), and
//! the sound from that.

use std::f32::consts::{PI, TAU};

use audio::rng::Rng;
use audio::SAMPLE_RATE;

use crate::delivery::{Delivery, Spoken};
use crate::sounds::{Manner, Sound};
use crate::voice::Voice;

const SR: f32 = SAMPLE_RATE as f32;

/// The samples of a frame.
const STEP: usize = SAMPLE_RATE as usize / 1000;

/// The resonances over the three a sound moves, Hz.
const UPPER: [f32; 5] = [3450.0, 4450.0, 5500.0, 6500.0, 7500.0];

/// How wide each resonance is, Hz.
const WIDTHS: [f32; 8] = [70.0, 95.0, 145.0, 230.0, 320.0, 420.0, 520.0, 620.0];

/// The nose's own resonance, Hz, and how far off it what it swallows lies
/// while it is open.
const NOSE: f32 = 270.0;
const SWALLOWED: f32 = 230.0;

/// The furthest a throat goes from the pitch it speaks at, semitones: a
/// tune that asks for more comes nearer it and never past.
const RANGE: f32 = 12.0;

/// How much of the air blown by is heard, against a pulse.
const AIR: f32 = 0.28;

/// A mouth at rest, Hz: what a vowel said without stress slides toward.
const REST: [f32; 3] = [500.0, 1450.0, 2500.0];

/// Closures a second in a trill.
const TRILL: f32 = 26.0;

/// The mouth and the throat at a moment.
#[derive(Clone, Copy, Debug, Default)]
struct Frame {
    mouth: [f32; 3],
    /// How strongly the throat sounds, and how much air is blown past it.
    sung: f32,
    blown: f32,
    /// How far the nose is open.
    nose: f32,
    /// Hz.
    pitch: f32,
    /// How hard the throat is pressed, 1 as in a stressed vowel.
    effort: f32,
}

/// The line as samples, mono, at no level in particular.
pub fn sound(said: &Delivery, voice: &Voice, rng: &Rng) -> Vec<f32> {
    let mouths = mouths(&said.sounds, voice.grain, &mut rng.fork(3));
    let frames = frames(said, &mouths, voice);
    let mut out = sing(&frames, voice, rng);
    even(&mut out, &frames);
    for (i, (spoken, mouth)) in said.sounds.iter().zip(&mouths).enumerate() {
        hiss(spoken, mouth[1], voice, &mut rng.fork(100 + i as u64), &mut out);
    }
    out
}

/// Where each sound has the mouth: a consonant's is part way to the vowels
/// beside it, the next one's more than the last one's. By `grain` a vowel
/// never comes out twice alike, and slides to rest where it is not stressed.
fn mouths(sounds: &[Spoken], grain: f32, rng: &mut Rng) -> Vec<[f32; 3]> {
    let mut astray = || 1.0 + 0.09 * grain * (rng.f32() - 0.5);
    let vowels: Vec<[f32; 3]> = sounds
        .iter()
        .map(|spoken| {
            let slid = if spoken.stressed { 0.0 } else { 0.18 * grain };
            std::array::from_fn(|k| (spoken.sound.mouth[k] + (REST[k] - spoken.sound.mouth[k]) * slid) * astray())
        })
        .collect();
    let vowel = |s: &(usize, &Spoken)| s.1.sound.manner == Manner::Vowel;
    let place = |(i, spoken): (usize, &Spoken)| {
        let Sound { manner, mouth, yields, .. } = spoken.sound;
        if manner == Manner::Vowel {
            return vowels[i];
        }
        let beside = |s: &(usize, &Spoken)| s.1.phrase == spoken.phrase;
        let next = sounds.iter().enumerate().skip(i).take_while(beside).find(vowel).map(|(i, _)| vowels[i]);
        let last = sounds.iter().enumerate().take(i).rev().take_while(beside).find(vowel).map(|(i, _)| vowels[i]);
        let toward = match (last, next) {
            (Some(last), Some(next)) => std::array::from_fn(|k| last[k] * 0.3 + next[k] * 0.7),
            (Some(one), None) | (None, Some(one)) => one,
            (None, None) => mouth,
        };
        std::array::from_fn(|k| {
            // The first resonance says how shut the mouth is, which is the consonant's
            let yields = if k == 0 && manner != Manner::Breath { yields * 0.25 } else { yields };
            mouth[k] + (toward[k] - mouth[k]) * yields
        })
    };
    sounds.iter().enumerate().map(place).collect()
}

/// How much of a sound that is shut and let go it is shut for.
fn shut(sound: &Sound) -> f32 {
    match (sound.manner, sound.voiced) {
        (Manner::Stop, false) => 0.66,
        (Manner::Stop, true) => 0.85,
        (Manner::Burst, _) => 0.45,
        _ => 0.0,
    }
}

/// How long the mouth takes to or from a vowel beside a sound, seconds.
fn reach(sound: Option<&Spoken>) -> f32 {
    match sound.map(|s| s.sound.manner) {
        None => 0.01,
        Some(Manner::Tap) => 0.03,
        Some(Manner::Stop | Manner::Burst) => 0.045,
        Some(Manner::Hiss | Manner::Nasal | Manner::Trill | Manner::Breath) => 0.05,
        Some(Manner::Vowel) => 0.07,
        Some(Manner::Glide) => sound.map_or(0.0, |s| s.sound.seconds.max(0.07)),
    }
}

/// How strongly the throat sounds and how much is blown past it, at `t`, 0
/// to 1, through `sound`.
fn throat(sound: &Sound, t: f32) -> (f32, f32) {
    let shut = t < shut(sound);
    match (sound.manner, sound.voiced) {
        // A vowel swells and dies: held level it is an organ pipe
        (Manner::Vowel, _) => (0.78 + 0.22 * (PI * t.powf(0.8)).sin(), 0.0),
        (Manner::Glide, _) => (0.72, 0.0),
        (Manner::Trill | Manner::Tap, _) => (0.85, 0.0),
        (Manner::Nasal, _) => (0.62, 0.0),
        (Manner::Breath, _) => (0.0, 0.55),
        (Manner::Stop, true) => (if shut { 0.14 } else { 0.5 }, 0.0),
        (Manner::Stop, false) => (0.0, if shut { 0.0 } else { 0.4 }),
        (_, true) => (0.4, 0.05),
        (_, false) => (0.0, 0.0),
    }
}

/// The value at `t` between `keys`, moments in order, eased from each to the
/// next. `from` is the key before the last one asked for.
fn between<const N: usize>(keys: &[(f32, [f32; N])], from: &mut usize, t: f32) -> [f32; N] {
    while *from + 1 < keys.len() && keys[*from + 1].0 <= t {
        *from += 1;
    }
    let (start, a) = keys[*from];
    let Some(&(end, b)) = keys.get(*from + 1) else { return a };
    let x = ((t - start) / (end - start).max(1e-6)).clamp(0.0, 1.0);
    let x = x * x * (3.0 - 2.0 * x);
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * x)
}

fn frames(said: &Delivery, mouths: &[[f32; 3]], voice: &Voice) -> Vec<Frame> {
    let sounds = &said.sounds;
    let mut shapes = Vec::with_capacity(sounds.len() * 2);
    for (i, (spoken, &mouth)) in sounds.iter().zip(mouths).enumerate() {
        let beside = |s: &&Spoken| s.phrase == spoken.phrase;
        let last = i.checked_sub(1).map(|i| &sounds[i]).filter(beside);
        let next = sounds.get(i + 1).filter(beside);
        let Spoken { from, seconds, ref sound, .. } = *spoken;
        let (a, b) = match sound.manner {
            Manner::Vowel => (reach(last).min(seconds * 0.45), seconds - reach(next).min(seconds * 0.45)),
            Manner::Stop | Manner::Burst => (0.0, seconds * shut(sound)),
            Manner::Hiss => (seconds * 0.1, seconds * 0.9),
            _ => (seconds * 0.3, seconds * 0.7),
        };
        shapes.push((from + a, mouth));
        shapes.push((from + b, mouth));
    }
    let tune: Vec<(f32, [f32; 1])> = said.tune.iter().map(|&(t, p)| (t, [p])).collect();

    let count = (said.seconds * 1000.0) as usize;
    let mut out = vec![Frame::default(); count];
    let (mut shape, mut note, mut now) = (0, 0, 0);
    for (n, frame) in out.iter_mut().enumerate() {
        let t = n as f32 / 1000.0;
        frame.mouth = between(&shapes, &mut shape, t);
        frame.pitch = between(&tune, &mut note, t)[0];
        while now + 1 < sounds.len() && sounds[now + 1].from <= t {
            now += 1;
        }
        let spoken = &sounds[now];
        let through = (t - spoken.from) / spoken.seconds;
        if !(0.0..1.0).contains(&through) {
            continue;
        }
        let (mut sung, blown) = throat(&spoken.sound, through);
        // What is half shut is well under a vowel, or the line hums on through it
        if spoken.sound.manner != Manner::Vowel {
            sung = sung.powf(1.0 + 1.2 * voice.grain);
        }
        // The last of a phrase lets go of its breath
        let ends = sounds.get(now + 1).is_none_or(|next| next.phrase != spoken.phrase);
        let dying = if ends { 1.0 - 0.75 * ((through - 0.4) / 0.6).max(0.0) } else { 1.0 };
        frame.sung = sung * spoken.loud * dying;
        frame.blown = (blown + voice.breath * 0.4 * sung) * spoken.loud;
        frame.nose = if spoken.sound.manner == Manner::Nasal { 1.0 } else { 0.0 };
        frame.effort = sung * spoken.loud * dying;
        // A mouth shut while the throat sounds holds the breath back, and the pitch sinks
        if spoken.sound.voiced && matches!(spoken.sound.manner, Manner::Stop | Manner::Hiss | Manner::Burst | Manner::Trill) {
            frame.pitch -= 1.6 * voice.grain;
        }
    }

    for k in 0..3 {
        smooth(&mut out, 5, |f| &mut f.mouth[k]);
    }
    smooth(&mut out, 5, |f| &mut f.sung);
    smooth(&mut out, 5, |f| &mut f.blown);
    smooth(&mut out, 12, |f| &mut f.nose);
    smooth(&mut out, 18, |f| &mut f.pitch);
    smooth(&mut out, 14, |f| &mut f.effort);
    for frame in &mut out {
        frame.pitch = voice.pitch * 2f32.powf((frame.pitch / RANGE).tanh() * RANGE / 12.0);
        for f in &mut frame.mouth {
            *f /= voice.head;
        }
        // A pitch over the first resonance is thin: a mouth opens to it
        frame.mouth[0] = frame.mouth[0].max(frame.pitch * 1.05);
    }
    for spoken in sounds {
        tremble(spoken, &mut out);
    }
    out
}

/// Evens what `of` a frame says over `reach` frames either way, twice, so
/// that it turns no corner.
fn smooth(frames: &mut [Frame], reach: usize, of: impl Fn(&mut Frame) -> &mut f32) {
    for _ in 0..2 {
        let was: Vec<f32> = frames.iter_mut().map(|f| *of(f)).collect();
        for (n, frame) in frames.iter_mut().enumerate() {
            let near = &was[n.saturating_sub(reach)..(n + reach + 1).min(was.len())];
            *of(frame) = near.iter().sum::<f32>() / near.len() as f32;
        }
    }
}

/// The tongue struck shut through a trill, or once in a tap.
fn tremble(spoken: &Spoken, frames: &mut [Frame]) {
    let (times, wide, deep) = match spoken.sound.manner {
        Manner::Trill => ((spoken.seconds * TRILL).round().max(2.0), 0.2, 0.88),
        Manner::Tap => (1.0, 0.3, 0.7),
        _ => return,
    };
    let from = (spoken.from * 1000.0) as usize;
    let count = (spoken.seconds * 1000.0) as usize;
    for (n, frame) in frames.iter_mut().skip(from).take(count).enumerate() {
        let x = (n as f32 / count as f32 * times).fract();
        let kept = 1.0 - deep * (-((x - 0.5) / wide).powi(2)).exp();
        frame.sung *= kept;
        frame.blown *= kept;
    }
}

/// Two poles at a frequency, or two zeros: a resonance, and what undoes it.
#[derive(Clone, Copy, Default)]
struct Pair {
    a: f32,
    b: f32,
    c: f32,
    last: [f32; 2],
}

impl Pair {
    fn tune(&mut self, freq: f32, width: f32) {
        let r = (-PI * width / SR).exp();
        self.c = -r * r;
        self.b = 2.0 * r * (TAU * freq.min(SR * 0.45) / SR).cos();
        self.a = 1.0 - self.b - self.c;
    }

    /// Stands `t` of the way from `one` to `other`.
    fn lean(&mut self, one: &Pair, other: &Pair, t: f32) {
        self.b = one.b + (other.b - one.b) * t;
        self.c = one.c + (other.c - one.c) * t;
        self.a = 1.0 - self.b - self.c;
    }

    fn ring(&mut self, x: f32) -> f32 {
        let y = self.a * x + self.b * self.last[0] + self.c * self.last[1];
        self.last = [y, self.last[0]];
        y
    }

    fn swallow(&mut self, x: f32) -> f32 {
        let y = (x - self.b * self.last[0] - self.c * self.last[1]) / self.a;
        self.last = [x, self.last[0]];
        y
    }
}

/// The throat through the mouth, with no hiss.
fn sing(frames: &[Frame], voice: &Voice, rng: &Rng) -> Vec<f32> {
    /// The pulse is worked out so many times a sample: where it breaks off
    /// falls between two, and moved to one of them it would rasp.
    const FINER: usize = 4;
    let (mut unsteady, mut air, mut stray) = (rng.fork(1), rng.fork(2), rng.fork(3));
    // What is a note in a steady throat is air in an uneven one from here up
    let hollow = 1.0 - (-TAU * 2600.0 / SR).exp();
    let mut under = 0.0f32;
    // Where the pitch strays to, and where from
    let (mut lean, mut drift) = (0.0f32, 0.0f32);

    let mut mouth = [Pair::default(); 8];
    let (mut nose, mut swallows) = (Pair::default(), Pair::default());
    nose.tune(NOSE, 100.0);
    let (mut phase, mut buzz) = (0.0f32, 0.0f32);
    let (mut quick, mut strong) = (1.0f32, 1.0f32);
    let mut out = Vec::with_capacity(frames.len() * STEP);
    for (n, frame) in frames.iter().enumerate() {
        let next = frames.get(n + 1).unwrap_or(frame);
        for (k, pair) in mouth.iter_mut().enumerate() {
            let freq = if k < 3 { frame.mouth[k] } else { UPPER[k - 3] / voice.head };
            let lax = 1.0 + 0.7 * voice.breath * f32::from(k == 0) + frame.nose;
            pair.tune(freq, WIDTHS[k] * lax);
        }
        // Open, the throat lets the lowest two leak down into the chest
        let shut = [mouth[0], mouth[1]];
        let leaky: [Pair; 2] = std::array::from_fn(|k| {
            let mut pair = Pair::default();
            pair.tune(frame.mouth[k] * (1.0 + 0.05 * voice.grain), WIDTHS[k] * (1.0 + 0.7 * voice.breath * f32::from(k == 0) + frame.nose + 2.2 * voice.grain));
            pair
        });
        swallows.tune(NOSE + SWALLOWED * frame.nose, 100.0);
        // No throat holds a pitch: it wanders a little, on no beat
        let t = n as f32 / 1000.0;
        let sway = 0.004 * ((TAU * 4.7 * t).sin() + (TAU * 7.1 * t).sin() + (TAU * 12.7 * t).sin());
        if n % 40 == 0 {
            lean = stray.f32() * 2.0 - 1.0;
        }
        drift += (lean - drift) * 0.02;
        let wander = 1.0 + sway * (1.0 - 0.5 * voice.grain) + 0.035 * drift * voice.grain;
        // A throat let go of shuts softly: less edge, and open for longer
        let slack = voice.grain * (1.0 - frame.effort).clamp(0.0, 1.0);
        let edge = voice.edge * (1.0 - 0.7 * slack);
        // The share of a pulse it is open for, and where its buzz falls away
        let open = 0.78 - 0.32 * edge;
        let dull = 1.0 - (-TAU * 1000.0 * 10f32.powf(edge) / SR).exp();
        let uneven = 1.0 + voice.grain * (0.6 + 1.6 * slack);
        for i in 0..STEP {
            let x = i as f32 / STEP as f32;
            let of = |a: f32, b: f32| a + (b - a) * x;
            let pitch = of(frame.pitch, next.pitch) * wander * quick;
            let mut pulse = 0.0;
            for _ in 0..FINER {
                phase += pitch / SR / FINER as f32;
                if phase >= 1.0 {
                    phase -= 1.0;
                    quick = 1.0 + 0.012 * uneven * (unsteady.f32() - 0.5);
                    strong = 1.0 + 0.10 * uneven * (unsteady.f32() - 0.5);
                }
                let through = phase / open;
                if through < 1.0 {
                    pulse += through * (2.0 - 3.0 * through) / FINER as f32;
                }
            }
            // A tone as strong as the pulse, and in step with it
            pulse += voice.round * (0.35 * (TAU * phase).sin() - pulse);
            buzz += dull * (pulse * strong - buzz);
            let gust = (air.f32() * 2.0 - 1.0) * if phase < open { 1.0 } else { 0.5 + 0.5 * voice.round };
            // High up a throat is breath more than note, however firm it is
            under += hollow * (gust - under);
            let high = (gust - under) * 0.18 * voice.grain * of(frame.sung, next.sung);
            let mut y = buzz * of(frame.sung, next.sung) + AIR * gust * of(frame.blown, next.blown) + high;
            y = swallows.swallow(nose.ring(y));
            if voice.grain > 0.0 {
                let through = (phase / open).min(1.0);
                let ajar = 6.75 * through * through * (1.0 - through);
                for (k, pair) in mouth.iter_mut().take(2).enumerate() {
                    pair.lean(&shut[k], &leaky[k], ajar);
                }
            }
            for pair in &mut mouth {
                y = pair.ring(y);
            }
            out.push(y);
        }
    }
    out
}

/// Brings what is sung to a loudness of 1 where it is sung whole, whatever
/// the voice: what a hiss is laid over by.
fn even(out: &mut [f32], frames: &[Frame]) {
    let loud = frames.iter().fold(0.0f32, |most, f| most.max(f.sung));
    let whole = out.chunks(STEP).zip(frames).filter(|(_, f)| f.sung > 0.6 * loud);
    let (sum, count) = whole.fold((0.0f32, 0), |(sum, count), (s, _)| (sum + s.iter().map(|v| v * v).sum::<f32>(), count + s.len()));
    if loud == 0.0 {
        // A hiss alone is laid over nothing
        return;
    }
    let gain = 1.0 / (sum / count.max(1) as f32).sqrt().max(1e-9);
    for v in out {
        *v *= gain;
    }
}

/// Lays the noise of `spoken` over `out`. `second` is where its mouth's
/// second resonance stands in a grown human.
fn hiss(spoken: &Spoken, second: f32, voice: &Voice, rng: &mut Rng, out: &mut [f32]) {
    let Spoken { ref sound, from, seconds, loud, .. } = *spoken;
    if sound.noise.is_empty() {
        return;
    }
    // Where it starts, how fast it comes, how long it holds and how it goes
    let (at, rise, hold, fall) = match sound.manner {
        Manner::Stop => (from + seconds * shut(sound), 0.001, 0.004, if sound.voiced { 0.010 } else { 0.022 }),
        Manner::Burst => (from + seconds * shut(sound), 0.003, seconds * (1.0 - shut(sound)) - 0.025, 0.035),
        _ => (from - 0.008, seconds * 0.35, seconds * 0.35, seconds * 0.3 + 0.016),
    };
    let count = ((rise + hold + fall) * SR) as usize;
    let mut sum = vec![0.0f32; count];
    for &(middle, width, strength) in sound.noise {
        let middle = if middle == 0.0 { second } else { middle } / voice.head;
        // Twice through, or a hiss rumbles under its band
        let (mut band, mut again) = (Band::new(middle, width), Band::new(middle, width));
        let one: Vec<f32> = (0..count).map(|_| again.pass(band.pass(rng.f32() * 2.0 - 1.0))).collect();
        let level = (one.iter().map(|v| v * v).sum::<f32>() / count as f32).sqrt().max(1e-9);
        sum.iter_mut().zip(&one).for_each(|(s, v)| *s += v / level * strength);
    }
    let strengths: f32 = sound.noise.iter().map(|b| b.2 * b.2).sum::<f32>().sqrt();
    // A throat that hoots has little breath behind it to hiss with
    let gain = sound.loud * loud * (0.55 + 0.55 * voice.edge) / strengths;
    let start = (at * SR).max(0.0) as usize;
    for (i, (o, s)) in out.iter_mut().skip(start).zip(&sum).enumerate() {
        let t = i as f32 / SR;
        let left = (rise + hold + fall - t) / fall;
        let shape = (t / rise).min(1.0) * left.clamp(0.0, 1.0);
        *o += s * gain * shape * shape;
    }
}

/// A band of a noise.
struct Band {
    gain: f32,
    b: f32,
    c: f32,
    x: [f32; 2],
    y: [f32; 2],
}

impl Band {
    fn new(middle: f32, width: f32) -> Self {
        let w = TAU * middle.min(SR * 0.42) / SR;
        let alpha = w.sin() * width / (2.0 * middle);
        let whole = 1.0 + alpha;
        Band { gain: alpha / whole, b: 2.0 * w.cos() / whole, c: -(1.0 - alpha) / whole, x: [0.0; 2], y: [0.0; 2] }
    }

    fn pass(&mut self, x: f32) -> f32 {
        let y = self.gain * (x - self.x[1]) + self.b * self.y[0] + self.c * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}
