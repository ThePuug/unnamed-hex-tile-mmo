//! Says a line of English in a people's tongue, or cries out as it does, into
//! a WAV file.

use std::path::PathBuf;
use std::time::Instant;

use clap::Parser;
use voice::tongue::TONGUES;
use voice::{Cry, Mood, Tongue, Voice};

#[derive(Parser)]
struct Args {
    /// The line, in English.
    #[arg(required_unless_present = "cry", default_value = "")]
    line: String,
    /// In place of a line: strike, heave, hurt or fall.
    #[arg(long)]
    cry: Option<String>,
    /// Whose tongue: human, catkin or owlkin.
    #[arg(long, default_value = "human")]
    people: String,
    /// Which of the people's voices.
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// plain, pleased, weary or alarmed.
    #[arg(long, default_value = "plain")]
    mood: String,
    /// The same line said another time.
    #[arg(long, default_value_t = 1)]
    take: u64,
    #[arg(long)]
    out: Option<PathBuf>,
}

/// The one of `all` called `name`, whatever its case.
fn named<T: Copy + std::fmt::Debug>(what: &str, all: &[T], name: &str) -> Result<T, String> {
    let called = |one: &T| format!("{one:?}").to_lowercase();
    all.iter().find(|one| called(one) == name).copied().ok_or_else(|| format!("no {what} `{name}`: {}", all.iter().map(called).collect::<Vec<_>>().join(", ")))
}

fn run(args: Args) -> Result<(), String> {
    let tongue = Tongue::of(&args.people).ok_or_else(|| format!("no people `{}`: {}", args.people, TONGUES.iter().map(|t| t.people).collect::<Vec<_>>().join(", ")))?;
    let mood = named("mood", &Mood::ALL, &args.mood)?;
    let cry = args.cry.as_deref().map(|cry| named("cry", &Cry::ALL, cry)).transpose()?;
    let voice = Voice::drawn(tongue, args.seed);
    let begun = Instant::now();
    let audio = match cry {
        Some(cry) => voice::cry(cry, tongue, &voice, args.take),
        None => voice::say(&args.line, tongue, &voice, mood, args.take),
    };
    let took = begun.elapsed();
    if audio.is_empty() {
        return Err("the line has no word in it".into());
    }
    let out = args.out.unwrap_or_else(|| format!("proofs/voice/{}-{}-{}.wav", args.people, args.seed, args.cry.unwrap_or(args.mood)).into());
    if let Some(folder) = out.parent() {
        std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    audio::encode::wav(&audio, &out)?;
    if cry.is_none() {
        println!("{}", voice::reading(&args.line, tongue));
    }
    println!("{voice:.2?}");
    println!("{} · {:.2} s, made in {:.0?}", out.display(), audio.len() as f32 / audio::SAMPLE_RATE as f32, took);
    Ok(())
}

fn main() {
    if let Err(why) = run(Args::parse()) {
        eprintln!("{why}");
        std::process::exit(1);
    }
}
