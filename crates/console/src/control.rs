//! The Control page: the server's settings (`common::settings`) as the
//! store keeps them, changed there directly, so it works with no server
//! running; and the server itself (`child`), started, stopped and
//! restarted here, and a client launched. A server that is running hears
//! each change from the store: a hot setting holds at once, a cold one
//! from its next start.
//!
//! The settings are laid by what they are about (`Subject`), a panel to
//! each, and a panel folds its advanced ones away until it is opened.
//!
//! The store is asked on a thread of its own, one question at a time, so
//! a store that is slow or gone never holds the window up.

use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

use common::settings::{store_url, Setting, Subject, Unit};
use eframe::egui;
use sqlx::postgres::{PgPool, PgPoolOptions};

use crate::{
    child::{Clients, Server, State},
    panel::{COLLAPSE, EXPAND},
    widgets::*,
};

/// How often the page reads the store while it shows.
const READ_EVERY: Duration = Duration::from_secs(2);

/// How long a stop or a restart stays armed for its second click.
const ARMED_FOR: Duration = Duration::from_secs(5);

/// What the page asks of the store. Each is answered with every setting
/// kept, as it then stands.
enum Ask {
    Read,
    Set(Setting, i32),
}

/// What a click on the server's row asks for. One that drops every
/// player takes a second click.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Order {
    Start,
    Stop,
    Restart,
}

/// Every setting kept, by its number, or why the store did not answer.
type Answer = Result<Vec<(i32, i32)>, String>;

/// Where the store is, as the strip shows it: its host, port and
/// database, without the role and password its address carries.
pub fn store_address() -> String {
    address_of(&store_url())
}

fn address_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let place = rest.rsplit_once('@').map_or(rest, |(_, place)| place);
    place.split('?').next().unwrap_or(place).to_owned()
}

pub struct Page {
    asks: mpsc::Sender<Ask>,
    answers: mpsc::Receiver<Answer>,
    /// Whether an ask is out and unanswered.
    pending: bool,
    asked: Option<Instant>,
    /// What the store last answered.
    kept: Option<Answer>,
    /// Each setting's value as the page shows it, in `Setting::ALL`'s
    /// order: as kept, but for the one being typed.
    shown: [i32; Setting::ALL.len()],
    editing: Option<Setting>,
    /// Which subjects show their advanced settings too, in
    /// `Subject::ALL`'s order.
    open: [bool; Subject::ALL.len()],
    armed: Option<(Order, Instant)>,
}

impl Page {
    pub fn new() -> Self {
        let (asks, asked) = mpsc::channel();
        let (answer, answers) = mpsc::channel();
        std::thread::spawn(move || work(asked, answer));
        Self { asks, answers, pending: false, asked: None, kept: None, shown: Setting::ALL.map(Setting::default), editing: None, open: [false; Subject::ALL.len()], armed: None }
    }

    fn ask(&mut self, ask: Ask) {
        self.pending = self.asks.send(ask).is_ok();
        self.asked = Some(Instant::now());
    }

    /// A setting's value as kept: as built where the store holds no row
    /// for it.
    fn kept(&self, setting: Setting) -> i32 {
        let rows = self.kept.as_ref().and_then(|kept| kept.as_ref().ok());
        rows.and_then(|rows| rows.iter().find(|row| row.0 == setting.id())).map_or(setting.default(), |row| setting.held(row.1))
    }

    /// Takes the store's answers, and reads it again when the last read
    /// is old.
    fn keep_up(&mut self) {
        while let Ok(answer) = self.answers.try_recv() {
            self.pending = false;
            self.kept = Some(answer);
            for (at, setting) in Setting::ALL.into_iter().enumerate() {
                if self.editing != Some(setting) {
                    self.shown[at] = self.kept(setting);
                }
            }
        }
        if !self.pending && self.asked.is_none_or(|asked| asked.elapsed() >= READ_EVERY) {
            self.ask(Ask::Read);
        }
    }

    /// The store's state, for the status line.
    pub fn status(&self) -> (&'static str, egui::Color32) {
        match &self.kept {
            None => ("ASKING", COLOR_DIM),
            Some(Ok(_)) => ("CONNECTED", COLOR_NORMAL),
            Some(Err(_)) => ("NO STORE", COLOR_CRITICAL),
        }
    }

    /// Draws the page: the processes' row, then the settings, half the
    /// subjects down each half of the page.
    pub fn draw(&mut self, ui: &mut egui::Ui, server: &mut Server, clients: &mut Clients) {
        self.keep_up();
        // A value's field, drawn as the buttons are: bright on the dark
        let widgets = &mut ui.visuals_mut().widgets;
        for (state, edge) in [(&mut widgets.inactive, COLOR_DIM), (&mut widgets.hovered, COLOR_NORMAL), (&mut widgets.active, COLOR_NORMAL)] {
            state.weak_bg_fill = COLOR_FIELD;
            state.bg_fill = COLOR_FIELD;
            state.bg_stroke = egui::Stroke::new(1.0_f32, edge);
            state.fg_stroke = egui::Stroke::new(1.0_f32, COLOR_NORMAL);
        }
        self.draw_processes(ui, server, clients);
        ui.add_space(8.0);
        if let Some(Err(why)) = &self.kept {
            // The store answers and has no table yet: a server makes it as it starts
            if why.contains("\"setting\" does not exist") {
                ui.label(colored_mono("  This store has no settings yet. START the server once and they show here.", COLOR_WARN));
            } else {
                ui.label(colored_mono(&format!("  The store at {} does not answer: {why}", store_address()), COLOR_CRITICAL));
            }
            return;
        }
        if self.kept.is_none() {
            ui.label(colored_mono("  ASKING THE STORE...", COLOR_DIM));
            return;
        }

        ui.label(colored_mono("  Click a value to type it, or drag it; click a switch to flip it. A change applies immediately, for every player, but where it says otherwise.", COLOR_BORDER));
        ui.add_space(8.0);
        // The settings alone scroll, the processes over them always in reach
        self.editing = egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.draw_settings(ui)).inner;
    }

    /// Every subject's panel, in two columns. The setting being typed or
    /// dragged, if one is.
    fn draw_settings(&mut self, ui: &mut egui::Ui) -> Option<Setting> {
        let mut editing = None;
        ui.columns(2, |halves| {
            for (half, subjects) in halves.iter_mut().zip(Subject::ALL.chunks(Subject::ALL.len().div_ceil(2))) {
                for &subject in subjects {
                    editing = editing.or(self.draw_subject(half, subject));
                    half.add_space(8.0);
                }
            }
        });
        editing
    }

    /// One subject's panel: its settings, the advanced after the rest and
    /// only while it is open. Folded, its label counts those it hides, and
    /// how many of them are not as built. The setting being typed or
    /// dragged, if it is one of these.
    fn draw_subject(&mut self, ui: &mut egui::Ui, subject: Subject) -> Option<Setting> {
        let (advanced, plain): (Vec<Setting>, Vec<Setting>) = Setting::ALL.into_iter().filter(|setting| setting.subject() == subject).partition(|setting| setting.advanced());
        let open = self.open[subject as usize];
        let changed = advanced.iter().filter(|&&setting| self.kept(setting) != setting.default()).count();
        let label = match (open, changed) {
            (true, _) => subject.name().to_uppercase(),
            (false, 0) => format!("{}   {} MORE", subject.name().to_uppercase(), advanced.len()),
            (false, _) => format!("{}   {} MORE, {changed} CHANGED", subject.name().to_uppercase(), advanced.len()),
        };
        let mut editing = None;
        let clicked = draw_panel(ui, &label, if open { COLLAPSE } else { EXPAND }, |ui| {
            for setting in plain.into_iter().chain(advanced.into_iter().filter(|_| open)) {
                if self.draw_setting(ui, setting) {
                    editing = Some(setting);
                }
            }
        });
        if clicked {
            self.open[subject as usize] = !open;
        }
        editing
    }

    /// One setting's row: its value, to change, and what it is. Whether
    /// its value is being typed or dragged.
    fn draw_setting(&mut self, ui: &mut egui::Ui, setting: Setting) -> bool {
        let at = setting as usize;
        let kept = self.kept(setting);
        let (least, most) = setting.range();
        let mut editing = false;
        ui.horizontal(|ui| {
            ui.label(colored_mono(&format!("{:<19}", setting.name()), COLOR_NORMAL));
            let says = |value: i32| match (setting.unit(), value) {
                (Unit::Switch, 0) => "OFF".to_string(),
                (Unit::Switch, _) => "ON".to_string(),
                _ => value.to_string(),
            };
            if setting.unit() == Unit::Switch {
                if flip_switch(ui, self.shown[at] != 0) {
                    self.shown[at] = (self.shown[at] == 0) as i32;
                    self.ask(Ask::Set(setting, self.shown[at]));
                }
            } else {
                let field = ui.add_sized(VALUE_SIZE, egui::DragValue::new(&mut self.shown[at]).range(least..=most)).on_hover_text(format!("{least} to {most}"));
                editing = field.has_focus() || field.dragged();
                let done = field.lost_focus() || field.drag_stopped();
                if done && self.shown[at] != kept {
                    self.ask(Ask::Set(setting, self.shown[at]));
                }
            }
            ui.label(colored_mono(&format!("{:<7}", setting.unit().name()), COLOR_NORMAL));
            let unchanged = kept == setting.default();
            let color = if unchanged { COLOR_BORDER } else { COLOR_NORMAL };
            let sense = if unchanged { egui::Sense::hover() } else { egui::Sense::click() };
            let reset = egui::Button::new(colored_mono(RESET, color)).fill(COLOR_FIELD).stroke(egui::Stroke::new(1.0_f32, color)).sense(sense);
            if ui.add_sized(RESET_SIZE, reset).on_hover_text(format!("as built: {}", says(setting.default()))).clicked() {
                self.shown[at] = setting.default();
                self.ask(Ask::Set(setting, setting.default()));
            }
            ui.label(colored_mono(setting.says(), COLOR_DIM));
            if !setting.hot() {
                ui.label(colored_mono("AT NEXT START", COLOR_WARN));
            }
        });
        editing
    }

    /// The processes' row, a half of the page each: the server's, how it
    /// stands and the buttons that start, stop and restart it; and the
    /// clients', the button that launches one more and how many the
    /// console launched still run.
    fn draw_processes(&mut self, ui: &mut egui::Ui, server: &mut Server, clients: &mut Clients) {
        ui.columns(2, |halves| {
            self.draw_server(&mut halves[0], server);
            self.draw_clients(&mut halves[1], clients);
        });
    }

    fn draw_server(&mut self, ui: &mut egui::Ui, server: &mut Server) {
        let state = server.state();
        let running = matches!(state, State::Running(_));
        let (text, color) = match &state {
            State::Running(pid) => (format!("RUNNING  pid {pid}"), COLOR_NORMAL),
            State::Stopping(pid) => (format!("STOPPING pid {pid}, writing what it holds"), COLOR_WARN),
            State::Stopped(None) => ("STOPPED".to_string(), COLOR_DIM),
            State::Stopped(Some(went)) => (format!("STOPPED  it {went}"), if went == "stopped" { COLOR_DIM } else { COLOR_CRITICAL }),
        };
        draw_section(ui, "SERVER", |ui| {
            ui.horizontal(|ui| {
                let armed = self.armed.filter(|(_, at)| at.elapsed() < ARMED_FOR).map(|(order, _)| order);
                let mut order = None;
                for (wanted, label, enabled) in [(Order::Start, "START", matches!(state, State::Stopped(_))), (Order::Stop, "STOP", running), (Order::Restart, "RESTART", running)] {
                    let lit = armed == Some(wanted);
                    let label = if lit { format!("{label}: CLICK AGAIN") } else { label.to_string() };
                    if button(ui, &label, if lit { COLOR_CRITICAL } else { COLOR_WARN }, enabled) {
                        order = Some(wanted);
                    }
                }
                match order {
                    Some(Order::Start) => server.start(),
                    Some(wanted) if armed == Some(wanted) => {
                        self.armed = None;
                        if wanted == Order::Stop { server.stop() } else { server.restart() }
                    }
                    Some(wanted) => self.armed = Some((wanted, Instant::now())),
                    None => {}
                }
                ui.label(colored_mono(&format!("   {text}"), color));
            });
            ui.label(colored_mono("It stops with the console. STOP and RESTART drop every player.", COLOR_BORDER));
        });
    }

    fn draw_clients(&mut self, ui: &mut egui::Ui, clients: &mut Clients) {
        draw_section(ui, "CLIENT", |ui| {
            ui.horizontal(|ui| {
                if button(ui, "LAUNCH", COLOR_WARN, true) {
                    clients.launch();
                }
                let running = clients.running();
                ui.label(colored_mono(&format!("   {running} LAUNCHED"), if running == 0 { COLOR_DIM } else { COLOR_NORMAL }));
            });
            ui.label(colored_mono("One launched is its player's own, and stays as the console closes.", COLOR_BORDER));
        });
    }
}


/// What a button and a value's field are filled with: a step off the
/// page's ground, so their bright text and edge carry them.
const COLOR_FIELD: egui::Color32 = egui::Color32::from_rgb(22, 34, 22);

/// The slot a setting's value takes, field or switch, so every column
/// after it starts at one place on every row.
const VALUE_SIZE: [f32; 2] = [90.0, 18.0];

/// The reset button's size and glyph (nf-md-restore), the same on every row.
/// The glyph advances one cell and draws across two, so the space after it
/// gives the button the width it is drawn at to centre.
const RESET_SIZE: [f32; 2] = [26.0, 18.0];
const RESET: &str = "\u{F099B} ";

/// What a switch's track is filled with when on: lit, where off it is the
/// value fields' dark.
const COLOR_FIELD_LIT: egui::Color32 = egui::Color32::from_rgb(40, 72, 40);

/// A switch filling the value's slot: a square knob half its width that
/// slides right as it turns on, the track lighting as it goes, and OFF or
/// ON in the half the knob leaves. Whether it was clicked.
fn flip_switch(ui: &mut egui::Ui, on: bool) -> bool {
    let (track, response) = ui.allocate_exact_size(VALUE_SIZE.into(), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let how_on = ui.ctx().animate_bool_responsive(response.id, on);
    let between = |off: egui::Color32, on: egui::Color32| egui::Color32::from(egui::lerp(egui::Rgba::from(off)..=egui::Rgba::from(on), how_on));
    let lit = between(COLOR_DIM, COLOR_NORMAL);
    let edge = if response.hovered() { COLOR_NORMAL } else { lit };
    let half = 0.5 * track.width();
    let painter = ui.painter();
    painter.rect(track, 0.0, between(COLOR_FIELD, COLOR_FIELD_LIT), egui::Stroke::new(1.0_f32, edge), egui::StrokeKind::Inside);
    let (says, side) = if on { ("ON", track.left()) } else { ("OFF", track.left() + half) };
    painter.text(egui::pos2(side + 0.5 * half, track.center().y), egui::Align2::CENTER_CENTER, says, mono_font(), lit);
    let knob = egui::Rect::from_min_size(egui::pos2(track.left() + how_on * half, track.top()), egui::vec2(half, track.height())).shrink(3.0);
    painter.rect_filled(knob, 0.0, lit);
    response.clicked()
}

/// A button reading `text` in `color`, edged in it; one that cannot be
/// pressed is edged and lettered in the page's border colour and takes
/// no click. Whether it was clicked.
fn button(ui: &mut egui::Ui, text: &str, color: egui::Color32, enabled: bool) -> bool {
    let color = if enabled { color } else { COLOR_BORDER };
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let button = egui::Button::new(colored_mono(text, color)).fill(COLOR_FIELD).stroke(egui::Stroke::new(1.0_f32, color)).sense(sense);
    ui.add(button).clicked()
}

/// Answers each ask in turn for as long as the page lives, on a
/// connection opened at the first and again after any that fails.
fn work(asks: mpsc::Receiver<Ask>, answers: mpsc::Sender<Answer>) {
    let mut pool = None;
    for ask in asks {
        let answer = futures_lite::future::block_on(answer(&mut pool, ask));
        if answer.is_err() {
            pool = None;
        }
        if answers.send(answer.map_err(|e| e.to_string())).is_err() {
            return;
        }
    }
}

async fn answer(pool: &mut Option<PgPool>, ask: Ask) -> Result<Vec<(i32, i32)>, sqlx::Error> {
    let pool = match pool {
        Some(pool) => pool,
        None => pool.insert(PgPoolOptions::new().max_connections(1).acquire_timeout(Duration::from_secs(3)).connect(&store_url()).await?),
    };
    match ask {
        Ask::Read => {}
        Ask::Set(setting, value) => {
            sqlx::query("INSERT INTO setting (id, value) VALUES ($1, $2) ON CONFLICT (id) DO UPDATE SET value = EXCLUDED.value")
                .bind(setting.id())
                .bind(setting.held(value))
                .execute(&*pool)
                .await?;
        }
    }
    sqlx::query_as("SELECT id, value FROM setting").fetch_all(&*pool).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stores_address_is_shown_without_its_role_or_password() {
        assert_eq!(address_of("postgres://mmo:secret@localhost:5432/mmo"), "localhost:5432/mmo");
        assert_eq!(address_of("postgres://mmo:p@ss@db.example:5432/mmo?sslmode=require"), "db.example:5432/mmo");
        assert_eq!(address_of("postgres://localhost/mmo"), "localhost/mmo");
    }

    /// The window does not grow, so the page with every subject open keeps
    /// to it, the settings scrolling, and each row fits its half.
    #[test]
    fn the_page_keeps_to_the_window_with_every_subject_open() {
        let ctx = egui::Context::default();
        load_fonts(&ctx);
        let mut page = Page::new();
        // As answered by a store that keeps none, and asking it nothing
        (page.kept, page.pending, page.open) = (Some(Ok(Vec::new())), true, [true; Subject::ALL.len()]);
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, crate::WINDOW.into());
        let mut reached = egui::Pos2::ZERO;
        // Fonts load as the first frame ends, and are laid with from the next
        for _ in 0..2 {
            let input = egui::RawInput { screen_rect: Some(window), ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(crate::frame()).show(ctx, |ui| {
                    // The strip of pages stands over it
                    ui.label(colored_mono("CONTROL", COLOR_CONTROL));
                    ui.add_space(4.0);
                    page.draw(ui, &mut Server::default(), &mut Clients::default());
                    reached = ui.min_rect().max;
                });
            });
        }
        assert!(reached.x <= window.max.x && reached.y <= window.max.y, "the page reaches {reached:?} of {:?}", window.max);
    }

    /// On the store `DATABASE_URL` names: the console starts a server,
    /// which hears a hot setting written here; a restart leaves another
    /// process running; and a stop leaves none. Puts the setting back as
    /// built.
    #[test]
    #[ignore = "needs the store, and starts a server on it"]
    fn the_console_starts_a_server_that_hears_it_and_stops_with_it() {
        fn wait(server: &mut Server, wanted: impl Fn(&State) -> bool) -> State {
            let asked = Instant::now();
            while !wanted(&server.state()) {
                assert!(asked.elapsed() < Duration::from_secs(120), "the server stands {:?}", server.state());
                std::thread::sleep(Duration::from_millis(200));
            }
            server.state()
        }
        let mut server = Server::default();
        server.start();
        let State::Running(first) = wait(&mut server, |state| matches!(state, State::Running(_))) else { unreachable!() };
        // Long enough to be built, to open the store and to listen on it
        std::thread::sleep(Duration::from_secs(40));
        assert_eq!(server.state(), State::Running(first), "the server stays up");

        let setting = Setting::DensShown;
        let mut pool = None;
        let rows = futures_lite::future::block_on(answer(&mut pool, Ask::Set(setting, 7))).unwrap();
        assert!(rows.contains(&(setting.id(), 7)));
        std::thread::sleep(Duration::from_secs(2));
        futures_lite::future::block_on(answer(&mut pool, Ask::Set(setting, setting.default()))).unwrap();
        std::thread::sleep(Duration::from_secs(2));

        server.restart();
        wait(&mut server, |state| matches!(state, State::Running(pid) if *pid != first));
        std::thread::sleep(Duration::from_secs(20));

        server.stop();
        assert_eq!(wait(&mut server, |state| matches!(state, State::Stopped(_))), State::Stopped(Some("stopped".to_string())));
    }
}
