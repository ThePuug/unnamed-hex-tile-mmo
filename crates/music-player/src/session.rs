//! The player past its window: a thread that carries it on whatever is on
//! the screen, and what it and the system's own controls, on the lock
//! screen, in the shade and on a pair of headphones, tell each other. The
//! other side of it is `android/java`: `PlayerService` keeps the system from
//! stopping the program while it plays, and `PlayerActivity` is where each
//! side calls the other.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use eframe::egui;
use jni::objects::{GlobalRef, JClass, JObject, JValue};
use jni::sys::{jboolean, jint, jlong};
use jni::{JNIEnv, JavaVM};
use music::pieces::TRACKS;
use music::render::SAMPLE_RATE;
use winit::platform::android::activity::AndroidApp;

use crate::player::Player;
use crate::theme::title;

/// How often the player is carried on: well under the rest between plays.
const STEP: Duration = Duration::from_millis(100);

/// How far the playhead may be from where the system was last told it is
/// and would have come to since, seconds: further is a seek.
const ASTRAY_S: f64 = 1.0;

/// What a play is doing, as `PlayerService` counts it.
const PAUSED: jint = 0;
const PLAYING: jint = 1;
const COMPOSING: jint = 2;

/// What the system's controls ask, as `PlayerActivity` counts it.
const PLAY: jint = 0;
const PAUSE: jint = 1;
const NEXT: jint = 2;
const PREVIOUS: jint = 3;
const SEEK: jint = 4;

static PLAYER: OnceLock<Arc<Mutex<Player>>> = OnceLock::new();
static WINDOW: OnceLock<egui::Context> = OnceLock::new();

/// Whether the back button was pressed and the window has yet to heed it.
static BACK: AtomicBool = AtomicBool::new(false);

/// Whether the window has nothing to go back from, so back leaves it.
static FIRST: AtomicBool = AtomicBool::new(true);

/// What the system was last told of the play.
#[derive(PartialEq)]
struct Told {
    name: String,
    band: &'static str,
    length_s: f64,
    state: jint,
}

/// Carries `player` on from a thread of its own for as long as the program
/// runs, telling the system what plays.
pub fn carry_on(app: &AndroidApp, player: Arc<Mutex<Player>>, window: egui::Context) {
    let _ = PLAYER.set(player.clone());
    let _ = WINDOW.set(window);
    // The activity's own class: one looked up by name from a thread of the
    // program's is looked for among the system's.
    let java = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.and_then(|vm| {
        let class = {
            let env = vm.attach_current_thread()?;
            let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
            let class = env.get_object_class(&activity)?;
            env.new_global_ref(class)?
        };
        Ok((vm, class))
    });
    std::thread::spawn(move || {
        let mut java = java.as_ref().map_err(|e| eprintln!("music-player: java: {e}")).ok().and_then(|(vm, class)| Some((vm.attach_current_thread_permanently().ok()?, class)));
        let mut last: Option<(Told, f64, Instant)> = None;
        let mut awake = false;
        loop {
            let (now, at, installing) = {
                let mut player = player.lock().unwrap();
                player.poll();
                (told(&player), player.position(), player.installing())
            };
            if let Some((env, class)) = &mut java {
                if installing != awake {
                    awake = installing;
                    call(env, class, "awake", "(Z)V", &[JValue::Bool(awake as jboolean)]);
                }
                let astray = |(then, from, when): &(Told, f64, Instant)| {
                    let ran = if then.state == PLAYING { when.elapsed().as_secs_f64() } else { 0.0 };
                    (at - (from + ran).min(then.length_s.max(*from))).abs() > ASTRAY_S
                };
                if let Some(now) = now.filter(|now| last.as_ref().is_none_or(|l| l.0 != *now || astray(l))) {
                    tell(env, class, &now, at);
                    last = Some((now, at, Instant::now()));
                }
            }
            std::thread::sleep(STEP);
        }
    });
}

/// What the system is told of the play, once there is one.
fn told(player: &Player) -> Option<Told> {
    let v = player.current()?;
    let length_s = v.take.as_ref().map_or(0.0, |t| t.audio.len() as f64 / SAMPLE_RATE as f64);
    let state = match (player.playing, &v.take) {
        (false, _) => PAUSED,
        (true, Some(_)) => PLAYING,
        (true, None) => COMPOSING,
    };
    Some(Told { name: title(TRACKS[v.piece].name), band: v.band.name, length_s, state })
}

fn tell(env: &mut JNIEnv, class: &GlobalRef, now: &Told, at: f64) {
    let ms = |s: f64| JValue::Long((s * 1000.0) as jlong);
    // The strings are let go with the frame: this thread never returns to
    // Java, which would let go of them otherwise.
    let _ = env.with_local_frame(8, |env| -> jni::errors::Result<()> {
        let (name, band) = (env.new_string(&now.name)?, env.new_string(now.band)?);
        call(env, class, "playing", "(Ljava/lang/String;Ljava/lang/String;JJI)V", &[JValue::Object(&name), JValue::Object(&band), ms(now.length_s), ms(at), JValue::Int(now.state)]);
        Ok(())
    });
}

fn call(env: &mut JNIEnv, class: &GlobalRef, name: &str, sig: &str, args: &[JValue]) {
    let class: &JClass = class.as_obj().into();
    if let Err(e) = env.call_static_method(class, name, sig, args) {
        eprintln!("music-player: {name}: {e}");
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
}

/// Whether the back button was pressed since this was last asked.
pub fn went_back() -> bool {
    BACK.swap(false, Ordering::Relaxed)
}

/// Says whether the window has nothing to go back from.
pub fn at_first(first: bool) {
    FIRST.store(first, Ordering::Relaxed);
}

/// The system's controls ask `what`, a seek of `at` milliseconds in.
#[no_mangle]
extern "system" fn Java_games_yasno_musicplayer_PlayerActivity_ask(_: JNIEnv, _: JClass, what: jint, at: jlong) {
    let Some(player) = PLAYER.get() else { return };
    let mut player = player.lock().unwrap();
    match what {
        PLAY => player.play(),
        PAUSE if player.playing => player.toggle_play(),
        NEXT => player.next(),
        PREVIOUS => player.previous(),
        SEEK => player.seek(at as f64 / 1000.0),
        _ => {}
    }
    if let Some(window) = WINDOW.get() {
        window.request_repaint();
    }
}

/// The back button: whether the window goes back, or is left.
#[no_mangle]
extern "system" fn Java_games_yasno_musicplayer_PlayerActivity_back(_: JNIEnv, _: JClass) -> jboolean {
    let goes = !FIRST.load(Ordering::Relaxed);
    if goes {
        BACK.store(true, Ordering::Relaxed);
        if let Some(window) = WINDOW.get() {
            window.request_repaint();
        }
    }
    goes as jboolean
}
