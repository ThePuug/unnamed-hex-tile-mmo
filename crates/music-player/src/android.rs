//! The player on Android: its window, opened by the system's own
//! `NativeActivity`. What moves the player on is no frame of it but a thread
//! (`session`), since nothing is drawn while the screen is out or another
//! program is on it.

use std::ffi::CStr;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, pos2};
use winit::platform::android::activity::AndroidApp;

use crate::opened;
use crate::phone::{self, Phone};
use crate::player::Player;
use crate::session;

/// GeneralUser GS as the package carries it.
const SOUNDFONT: &CStr = c"GeneralUser.sf2";

#[no_mangle]
fn android_main(app: AndroidApp) {
    if let Some(data) = app.internal_data_path() {
        // Set before the player starts a thread: `Bank::find` reads the one
        // and `user_data::folder` the other.
        std::env::set_var("XDG_DATA_HOME", &data);
        match unpacked(&app, &data) {
            Ok(font) => std::env::set_var("SOUNDFONT", font),
            Err(e) => eprintln!("music-player: the SoundFont: {e}"),
        }
    }
    // Egui's own OpenGL shaders place a letter in the font's texture, which is
    // up to 16384 wide, by the sixteen bits a phone's `mediump` has: past the
    // first thousand pixels each is drawn with a sliver of the next.
    let options = eframe::NativeOptions { android_app: Some(app.clone()), renderer: eframe::Renderer::Wgpu, ..Default::default() };
    if let Err(e) = eframe::run_native("Music Player", options, Box::new(|cc| {
        let player = Arc::new(Mutex::new(opened(cc)));
        session::carry_on(&app, player.clone(), cc.egui_ctx.clone());
        Ok(Box::new(Shown { app, player, phone: Phone::default() }))
    })) {
        eprintln!("music-player: {e}");
    }
    // The system may open the player again in this process, and an event
    // loop is made only once in one.
    std::process::exit(0);
}

/// The package's SoundFont as a file in `data`, which is what a bank is read
/// from: written there the first time, and again where the package has
/// another.
fn unpacked(app: &AndroidApp, data: &Path) -> io::Result<PathBuf> {
    let mut packed = app.asset_manager().open(SOUNDFONT).ok_or(io::ErrorKind::NotFound)?;
    let font = data.join("GeneralUser.sf2");
    if fs::metadata(&font).is_ok_and(|m| m.len() == packed.length() as u64) {
        return Ok(font);
    }
    let partial = font.with_extension("partial");
    io::copy(&mut packed, &mut File::create(&partial)?)?;
    fs::rename(&partial, &font)?;
    Ok(font)
}

struct Shown {
    app: AndroidApp,
    player: Arc<Mutex<Player>>,
    phone: Phone,
}

impl eframe::App for Shown {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if session::went_back() {
            self.phone.back();
        }
        let player = &mut self.player.lock().unwrap();
        let (r, own) = (self.app.content_rect(), ctx.native_pixels_per_point().unwrap_or(1.0));
        let (min, max) = (pos2(r.left as f32, r.top as f32), pos2(r.right as f32, r.bottom as f32));
        // The part of the screen the system's own bars leave: a touch under
        // one is the bar's. All of it until the system has said.
        let free = egui::Rect::from_min_max(min / ctx.pixels_per_point(), max / ctx.pixels_per_point()).intersect(ctx.screen_rect());
        if free.is_positive() {
            // From the pixels, which never move, and not from the points,
            // which the zoom itself moves.
            ctx.set_zoom_factor(((max - min) / own / phone::LEAST).min_elem().min(1.0));
            self.phone.show(ctx, free, player);
        } else {
            self.phone.show(ctx, ctx.screen_rect(), player);
        }
        session::at_first(self.phone.first());
    }
}
