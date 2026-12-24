//! Says a line of English in a people's tongue, into a WAV file.

use std::path::PathBuf;
use std::time::Instant;

use clap::Parser;
use voice::tongue::TONGUES;
use voice::{Mood, Tongue, Voice};

#[derive(Parser)]
struct Args {
    /// The line, in English.
    line: String,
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

fn run(args: Args) -> Result<(), String> {
    let tongue = Tongue::of(&args.people).ok_or_else(|| format!("no people `{}`: {}", args.people, TONGUES.iter().map(|t| t.people).collect::<Vec<_>>().join(", ")))?;
    let named = |mood: &Mood| format!("{mood:?}").to_lowercase();
    let mood = *Mood::ALL.iter().find(|m| named(m) == args.mood).ok_or_else(|| format!("no mood `{}`: {}", args.mood, Mood::ALL.iter().map(named).collect::<Vec<_>>().join(", ")))?;
    let voice = Voice::drawn(tongue, args.seed);
    let begun = Instant::now();
    let audio = voice::say(&args.line, tongue, &voice, mood, args.take);
    let took = begun.elapsed();
    if audio.is_empty() {
        return Err("the line has no word in it".into());
    }
    let out = args.out.unwrap_or_else(|| format!("proofs/voice/{}-{}-{}.wav", args.people, args.seed, args.mood).into());
    if let Some(folder) = out.parent() {
        std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    audio::encode::wav(&audio, &out)?;
    println!("{}", voice::reading(&args.line, tongue));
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
