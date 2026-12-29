//! The pages that change what the store holds, the Control page and the
//! Players page.
//!
//! The Control page is the server's settings (`common::settings`) as the
//! store keeps them, changed there directly, so it works with no server
//! running; and the server itself (`child`), started, stopped and
//! restarted here, and a client launched. A server that is running hears
//! each change from the store: a hot setting holds at once, a cold one
//! from its next start.
//!
//! Under the server is the login service's door (`login::door`), a switch
//! of its own: players may be shut out of a server that runs, and a server
//! may be stopped with the door left open, which the page warns of.
//!
//! The settings are laid by what they are about (`Subject`), a panel to
//! each, and a panel folds its advanced ones away until it is opened. A
//! switch over them lists the hot, the cold or both (`Show`).
//!
//! The Players page lists the players, each with the switch that makes it an
//! admin, which a running server hears as it does a setting.
//!
//! The store and the door are each asked on a thread of their own, one
//! question at a time, so one that is slow or gone never holds the window
//! up.

use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

use common::settings::{store_url, Setting, Subject, Unit};
use eframe::egui;
use login::door;
use sqlx::postgres::{PgPool, PgPoolOptions};

use crate::{
    child::{Clients, Server, State},
    panel::{COLLAPSE, EXPAND},
    widgets::*,
};

/// How often the page reads the store while it shows.
const READ_EVERY: Duration = Duration::from_secs(2);

/// How many players the page lists: every admin first, then those who
/// played last.
const LISTED: usize = 200;

/// How long what takes a second click stays armed for it.
const ARMED_FOR: Duration = Duration::from_secs(5);

/// How long CHECK takes no other click after one.
const CHECK_EVERY: Duration = Duration::from_secs(5);

/// How long the door's state flashes as it is confirmed, and each of the
/// flash's halves, lit and not.
const FLASH: Duration = Duration::from_millis(1000);
const FLASH_HALF: Duration = Duration::from_millis(200);

/// What the pages ask of the store. Each is answered with every setting
/// kept and the players, as they then stand.
enum Ask {
    Read,
    Set(Setting, i32),
    /// Whether the account by this number is an admin's.
    Mark(i64, bool),
}

/// A player as the page lists it: its account's number, whether that is an
/// admin's, what its character is called and how long since it was in the
/// world, in milliseconds of the world's calendar; none of either where it
/// has made none.
#[derive(Clone, Debug, PartialEq)]
struct Player {
    account: i64,
    admin: bool,
    name: Option<String>,
    since: Option<i64>,
}

/// What the store holds that the pages change.
#[derive(Default)]
struct Kept {
    /// Every setting kept, by its number.
    settings: Vec<(i32, i32)>,
    /// The first [`LISTED`] players, and whether there are more.
    players: Vec<Player>,
    more: bool,
}

/// What a click on the server's row asks for. One that drops every
/// player takes a second click.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Order {
    Start,
    Stop,
    Restart,
}

/// Which settings the page lists, by when a change to one holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Show {
    Hot,
    Cold,
    Both,
}

impl Show {
    const ALL: [Show; 3] = [Show::Hot, Show::Cold, Show::Both];

    fn label(self) -> &'static str {
        match self {
            Show::Hot => "HOT",
            Show::Cold => "COLD",
            Show::Both => "BOTH",
        }
    }

    fn lists(self, setting: Setting) -> bool {
        match self {
            Show::Hot => setting.hot(),
            Show::Cold => !setting.hot(),
            Show::Both => true,
        }
    }
}

/// What the store holds, or why it did not answer.
type Answer = Result<Kept, String>;

/// The login service's door as the page knows it. It is asked as the page
/// opens and by CHECK, and not again by itself: an open door is paid for as
/// it is asked, and little but this page changes it.
struct Door {
    /// Asks what is given it: to open or to shut, or only to look.
    asks: mpsc::Sender<Option<bool>>,
    answers: mpsc::Receiver<Result<bool, String>>,
    /// What is asked and unanswered.
    asked: Option<Option<bool>>,
    /// Whether it stands open, or why that is not known.
    stands: Option<Result<bool, String>>,
    /// When it was last looked at, and when last found open or shut.
    looked: Option<Instant>,
    found: Option<Instant>,
}

impl Door {
    /// The door worked by `answer`, which blocks.
    fn new(answer: impl Fn(Option<bool>) -> Result<bool, String> + Send + 'static) -> Self {
        let (asks, asked) = mpsc::channel();
        let (tell, answers) = mpsc::channel();
        std::thread::spawn(move || {
            for ask in asked {
                if tell.send(answer(ask)).is_err() {
                    return;
                }
            }
        });
        Self { asks, answers, asked: None, stands: None, looked: None, found: None }
    }

    fn ask(&mut self, ask: Option<bool>) {
        self.asked = self.asks.send(ask).is_ok().then_some(ask);
        if ask.is_none() {
            self.looked = Some(Instant::now());
        }
    }

    /// Whether CHECK may be clicked: nothing is asked, and it was not just
    /// clicked.
    fn may_look(&self) -> bool {
        self.asked.is_none() && self.looked.is_none_or(|looked| looked.elapsed() >= CHECK_EVERY)
    }

    /// Whether the state is in the lit half of its flash, or none where it
    /// flashes no more.
    fn flash(&self) -> Option<bool> {
        let since = self.found?.elapsed();
        (since < FLASH).then(|| since.as_millis() / FLASH_HALF.as_millis() % 2 == 0)
    }

    fn keep_up(&mut self) {
        while let Ok(answer) = self.answers.try_recv() {
            self.asked = None;
            self.found = answer.is_ok().then(Instant::now);
            self.stands = Some(answer);
        }
        if self.stands.is_none() && self.asked.is_none() {
            self.ask(None);
        }
    }
}

/// Works the live door: does what is asked, and says how it then stands.
fn work_door(ask: Option<bool>) -> Result<bool, String> {
    if let Some(open) = ask {
        door::set_open(open)?;
    }
    door::is_open()
}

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

/// Both pages: one thread answers what either asks of the store.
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
    show: Show,
    /// Which subjects show their advanced settings too, in
    /// `Subject::ALL`'s order.
    open: [bool; Subject::ALL.len()],
    armed: Option<(Order, Instant)>,
    /// The account a click would make an admin's, once it is clicked again.
    marking: Option<(i64, Instant)>,
    door: Door,
}

impl Page {
    pub fn new() -> Self {
        let (asks, asked) = mpsc::channel();
        let (answer, answers) = mpsc::channel();
        std::thread::spawn(move || work(asked, answer));
        Self { asks, answers, pending: false, asked: None, kept: None, shown: Setting::ALL.map(Setting::default), editing: None, show: Show::Both, open: [false; Subject::ALL.len()], armed: None, marking: None, door: Door::new(work_door) }
    }

    fn ask(&mut self, ask: Ask) {
        self.pending = self.asks.send(ask).is_ok();
        self.asked = Some(Instant::now());
    }

    /// A setting's value as kept: as built where the store holds no row
    /// for it.
    fn kept(&self, setting: Setting) -> i32 {
        let rows = self.kept.as_ref().and_then(|kept| kept.as_ref().ok()).map(|kept| &kept.settings);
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

    /// Whether the store has answered with what it holds. Where it has not,
    /// says so in the page's place.
    fn answered(&self, ui: &mut egui::Ui) -> bool {
        match &self.kept {
            Some(Ok(_)) => return true,
            // The store answers and has no table yet: a server makes it as it starts
            Some(Err(why)) if why.contains("\"setting\" does not exist") => {
                ui.label(colored_mono("  This store holds nothing yet. START the server once and it shows here.", COLOR_WARN))
            }
            Some(Err(why)) => ui.label(colored_mono(&format!("  The store at {} does not answer: {why}", store_address()), COLOR_CRITICAL)),
            None => ui.label(colored_mono("  ASKING THE STORE...", COLOR_DIM)),
        };
        false
    }

    /// Draws the Control page: the processes' row, then the settings, half
    /// the subjects down each half of the page.
    pub fn draw(&mut self, ui: &mut egui::Ui, server: &mut Server, clients: &mut Clients) {
        self.keep_up();
        self.door.keep_up();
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
        if !self.answered(ui) {
            return;
        }

        let show = self.draw_show(ui);
        ui.add_space(8.0);
        // The settings scroll, the processes over them always in reach
        self.editing = egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.draw_settings(ui)).inner;
        // After the rows: a value being typed is kept as its row is next
        // drawn, and this may take the row away
        self.show = show;
    }

    /// The switch between the hot settings, the cold and both, and how the
    /// settings are worked. What it is clicked to, or stands at.
    fn draw_show(&self, ui: &mut egui::Ui) -> Show {
        let mut show = self.show;
        ui.horizontal(|ui| {
            ui.label(colored_mono("  SHOW", COLOR_NORMAL));
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for choice in Show::ALL {
                    let lit = choice == self.show;
                    let label = if lit { format!("[{}]", choice.label()) } else { format!(" {} ", choice.label()) };
                    if button(ui, &label, if lit { COLOR_NORMAL } else { COLOR_DIM }, true) {
                        show = choice;
                    }
                }
            });
            ui.label(colored_mono("  Click a value to type it, or drag it; click a switch to flip it. A change to a hot one applies immediately, for every player; to a cold one, at the server's next start.", COLOR_BORDER));
        });
        show
    }

    /// The settings of `subject` the page lists.
    fn listed(&self, subject: Subject) -> impl Iterator<Item = Setting> + use<> {
        let show = self.show;
        Setting::ALL.into_iter().filter(move |&setting| setting.subject() == subject && show.lists(setting))
    }

    /// The panel of every subject with a setting listed, in two columns. The
    /// setting being typed or dragged, if one is.
    fn draw_settings(&mut self, ui: &mut egui::Ui) -> Option<Setting> {
        let mut editing = None;
        let subjects: Vec<Subject> = Subject::ALL.into_iter().filter(|&subject| self.listed(subject).next().is_some()).collect();
        ui.columns(2, |halves| {
            for (half, subjects) in halves.iter_mut().zip(subjects.chunks(subjects.len().div_ceil(2).max(1))) {
                for &subject in subjects {
                    editing = editing.or(self.draw_subject(half, subject));
                    half.add_space(8.0);
                }
            }
        });
        editing
    }

    /// One subject's panel: its settings listed, the advanced after the rest
    /// and only while it is open. Folded, its label counts those it hides,
    /// and how many of them are not as built; with none to hide it does not
    /// fold. The setting being typed or dragged, if it is one of these.
    fn draw_subject(&mut self, ui: &mut egui::Ui, subject: Subject) -> Option<Setting> {
        let (advanced, plain): (Vec<Setting>, Vec<Setting>) = self.listed(subject).partition(|setting| setting.advanced());
        let open = self.open[subject as usize];
        let changed = advanced.iter().filter(|&&setting| self.kept(setting) != setting.default()).count();
        let name = subject.name().to_uppercase();
        let folds = !advanced.is_empty();
        let label = match (open, changed) {
            (true, _) => name.clone(),
            (false, 0) => format!("{name}   {} MORE", advanced.len()),
            (false, _) => format!("{name}   {} MORE, {changed} CHANGED", advanced.len()),
        };
        let mut editing = None;
        let rows = |ui: &mut egui::Ui| {
            for setting in plain.into_iter().chain(advanced.into_iter().filter(|_| open)) {
                if self.draw_setting(ui, setting) {
                    editing = Some(setting);
                }
            }
        };
        if !folds {
            draw_section(ui, &name, rows);
        } else if draw_panel(ui, &label, if open { COLLAPSE } else { EXPAND }, rows) {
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
            ui.label(colored_mono(&format!("{:<NAME_CHARS$}", setting.name()), COLOR_NORMAL));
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
            ui.label(colored_mono(&format!("{:<UNIT_CHARS$}", setting.unit().name()), COLOR_NORMAL));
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

    /// Draws the Players page: each one's switch, that makes it an admin, and
    /// when it last played. Turned on it takes a second click, since an admin
    /// may undo what every player did.
    pub fn draw_players(&mut self, ui: &mut egui::Ui) {
        self.keep_up();
        if !self.answered(ui) {
            return;
        }
        let Some(Ok(kept)) = &self.kept else { return };
        let marking = self.marking.filter(|(_, at)| at.elapsed() < ARMED_FOR).map(|(account, _)| account);
        let mut flipped = None;
        ui.label(colored_mono("The server does what an admin asks from the dev console, which only an admin build of the client has.", COLOR_BORDER));
        ui.add_space(8.0);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if kept.players.is_empty() {
                ui.label(colored_mono("No one has played yet.", COLOR_DIM));
            }
            for player in &kept.players {
                ui.horizontal(|ui| {
                    let name = player.name.clone().unwrap_or_else(|| format!("no character {}", player.account));
                    ui.label(colored_mono(&format!("{name:<NAME_CHARS$}"), if player.name.is_some() { COLOR_NORMAL } else { COLOR_DIM }));
                    if ui.push_id(player.account, |ui| flip_switch(ui, player.admin)).inner {
                        flipped = Some((player.account, !player.admin));
                    }
                    ui.label(colored_mono("admin  ", COLOR_NORMAL));
                    let last = player.since.map_or_else(|| "never in the world".to_owned(), ago);
                    ui.label(colored_mono(&format!("{last:<20}"), COLOR_DIM));
                    if marking == Some(player.account) {
                        ui.label(colored_mono("CLICK AGAIN: an admin can roll the whole world back", COLOR_CRITICAL));
                    }
                });
            }
            if kept.more {
                ui.label(colored_mono(&format!("The {LISTED} who played last are listed."), COLOR_BORDER));
            }
        });
        match flipped {
            Some((account, true)) if marking != Some(account) => self.marking = Some((account, Instant::now())),
            Some((account, admin)) => {
                self.marking = None;
                self.ask(Ask::Mark(account, admin));
            }
            None => {}
        }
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
            self.draw_door(ui, matches!(state, State::Stopped(_)));
            ui.label(colored_mono("It stops with the console. STOP and RESTART drop every player.", COLOR_BORDER));
        });
    }

    /// The door's row: its switch, CHECK, which asks how it stands now, and
    /// what that comes to with the server `stopped` or not, flashing as it
    /// is confirmed. The switch shows how the door last stood, and takes no
    /// click until that is known.
    fn draw_door(&mut self, ui: &mut egui::Ui, stopped: bool) {
        let stands = self.door.stands.clone();
        let open = matches!(stands, Some(Ok(true)));
        let (text, color) = match (self.door.asked, &stands) {
            (Some(Some(true)), _) => ("OPENING...".to_owned(), COLOR_WARN),
            (Some(Some(false)), _) => ("SHUTTING...".to_owned(), COLOR_WARN),
            (Some(None), _) | (None, None) => ("ASKING...".to_owned(), COLOR_DIM),
            (None, Some(Err(why))) => (why.clone(), COLOR_CRITICAL),
            (None, Some(Ok(true))) if stopped => ("OPEN, and no server runs here: every ask to join is paid for".to_owned(), COLOR_WARN),
            (None, Some(Ok(true))) => ("OPEN    players can join".to_owned(), COLOR_NORMAL),
            (None, Some(Ok(false))) => ("SHUT    no one new can join; those in the world stay".to_owned(), COLOR_DIM),
        };
        ui.horizontal(|ui| {
            let known = self.door.asked.is_none() && matches!(stands, Some(Ok(_)));
            ui.label(colored_mono("JOINING", COLOR_NORMAL));
            if ui.add_enabled_ui(known, |ui| flip_switch(ui, open)).inner {
                self.door.ask(Some(!open));
            }
            if button(ui, "CHECK", COLOR_WARN, self.door.may_look()) {
                self.door.ask(None);
            }
            let flash = self.door.flash();
            let lit = flash == Some(true);
            let mut said = colored_mono(&format!(" {text} "), if lit { COLOR_FIELD } else { color });
            if lit {
                said.sections[0].format.background = color;
            }
            ui.add(egui::Label::new(said).truncate());
            // The flash's next half, and CHECK's return, are drawn with nothing clicked
            if flash.is_some() || !self.door.may_look() {
                ui.ctx().request_repaint_after(FLASH_HALF / 2);
            }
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

/// How many characters a row keeps for its name, and for the unit its value
/// counts: a longer one pushes the rest of its row out of line.
const NAME_CHARS: usize = 19;
const UNIT_CHARS: usize = 7;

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

/// How long ago something `since` milliseconds past was, in the largest
/// measure it is one of.
fn ago(since: i64) -> String {
    const MINUTE: i64 = 60 * 1000;
    let (count, measure) = match since / MINUTE {
        minutes if minutes < 1 => return "just now".to_owned(),
        minutes if minutes < 60 => (minutes, "minute"),
        minutes if minutes < 24 * 60 => (minutes / 60, "hour"),
        minutes => (minutes / (24 * 60), "day"),
    };
    format!("{count} {measure}{} ago", if count == 1 { "" } else { "s" })
}

/// The players as the page lists them, one past [`LISTED`] where there are
/// more. None where the store was last opened by a server older than what
/// is asked: the next to start brings it up to date.
async fn players(pool: &PgPool) -> Result<Vec<Player>, sqlx::Error> {
    type Row = (i64, bool, Option<String>, Option<i64>);
    let rows: Result<Vec<Row>, sqlx::Error> = sqlx::query_as(
        "WITH clock AS (
             SELECT COALESCE((SELECT held FROM calendar), (EXTRACT(EPOCH FROM now()) * 1000)::BIGINT + COALESCE((SELECT shift FROM calendar), 0)) AS now
         )
         SELECT a.id, a.admin, c.name, clock.now - c.seen
         FROM account a CROSS JOIN clock
         LEFT JOIN LATERAL (SELECT name, seen FROM player_character WHERE account = a.id ORDER BY id LIMIT 1) c ON TRUE
         ORDER BY a.admin DESC, c.seen DESC NULLS LAST, a.id
         LIMIT $1",
    )
    .bind(LISTED as i64 + 1)
    .fetch_all(pool)
    .await;
    /// PostgreSQL's words for a table and a column there is none of.
    const NONE_SUCH: [&str; 2] = ["42P01", "42703"];
    match rows {
        Err(sqlx::Error::Database(e)) if e.code().is_some_and(|code| NONE_SUCH.contains(&&*code)) => Ok(Vec::new()),
        rows => Ok(rows?.into_iter().map(|(account, admin, name, since)| Player { account, admin, name, since }).collect()),
    }
}

async fn answer(pool: &mut Option<PgPool>, ask: Ask) -> Result<Kept, sqlx::Error> {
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
        Ask::Mark(account, admin) => {
            sqlx::query("UPDATE account SET admin = $2 WHERE id = $1").bind(account).bind(admin).execute(&*pool).await?;
        }
    }
    let settings = sqlx::query_as("SELECT id, value FROM setting").fetch_all(&*pool).await?;
    let mut players = players(pool).await?;
    let more = players.len() > LISTED;
    players.truncate(LISTED);
    Ok(Kept { settings, players, more })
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

    #[test]
    fn every_settings_name_and_unit_fit_their_columns() {
        for setting in Setting::ALL {
            assert!(setting.name().chars().count() <= NAME_CHARS, "{:?}", setting.name());
            assert!(setting.unit().name().chars().count() <= UNIT_CHARS, "{:?} of {setting:?}", setting.unit().name());
        }
    }

    /// The window does not grow, so the Control page with every subject open
    /// and the Players page, full, keep to it, scrolling, and each row fits.
    #[test]
    fn the_pages_keep_to_the_window_with_all_they_may_hold() {
        let ctx = egui::Context::default();
        load_fonts(&ctx);
        let mut page = Page::new();
        page.door = Door::new(|_| Ok(true));
        // As answered by a store that keeps no setting and many players, and
        // asking it nothing
        let players = (0..LISTED as i64).map(|account| Player { account, admin: account < 3, name: (account % 5 > 0).then(|| "Щ".repeat(16)), since: Some(account * 9_000_000) }).collect();
        (page.kept, page.pending, page.open) = (Some(Ok(Kept { settings: Vec::new(), players, more: true })), true, [true; Subject::ALL.len()]);
        page.marking = Some((7, Instant::now()));
        page.door.stands = Some(Err("ERROR: (gcloud.run.services.add-iam-policy-binding) a reason as long as gcloud's are, ".repeat(4)));
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, crate::WINDOW.into());
        let mut reached = egui::Pos2::ZERO;
        // Fonts load as the first frame ends, and are laid with from the next
        let shown = [Show::Both].into_iter().chain(Show::ALL).map(Some).chain([None]);
        for (frame, show) in shown.enumerate() {
            let input = egui::RawInput { screen_rect: Some(window), ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(crate::frame()).show(ctx, |ui| {
                    // The strip of pages stands over it
                    ui.label(colored_mono("CONTROL", COLOR_CONTROL));
                    ui.add_space(4.0);
                    if let Some(show) = show {
                        page.show = show;
                        page.draw(ui, &mut Server::default(), &mut Clients::default());
                    } else {
                        page.draw_players(ui);
                    }
                    reached = ui.min_rect().max;
                });
            });
            assert!(frame == 0 || reached.x <= window.max.x && reached.y <= window.max.y, "showing {show:?} the page reaches {reached:?} of {:?}", window.max);
        }
    }

    /// The switch as it is worked: a click arms it and a second makes the
    /// player an admin; one click unmakes one.
    #[test]
    fn a_player_is_made_an_admin_by_a_second_click_and_unmade_by_the_first() {
        let ctx = egui::Context::default();
        load_fonts(&ctx);
        let mut page = Page::new();
        page.door = Door::new(|_| Ok(true));
        let (asks, asked) = mpsc::channel();
        page.asks = asks;
        let listed = |admin| Some(Ok(Kept { settings: Vec::new(), players: vec![Player { account: 5, admin, name: Some("Reed".to_owned()), since: Some(0) }], more: false }));
        let frame = |page: &mut Page, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, crate::WINDOW.into())), events, ..Default::default() };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| page.draw_players(ui));
            }).platform_output.cursor_icon
        };
        page.kept = listed(false);
        (0..2).for_each(|_| { frame(&mut page, Vec::new()); });
        // The switch is the one thing there that shows a hand
        let places = (0..12).flat_map(|row| (0..60).map(move |column| egui::pos2(10.0 * column as f32, 10.0 * row as f32)));
        let switch = places.into_iter().find(|&at| {
            frame(&mut page, vec![egui::Event::PointerMoved(at)]);
            frame(&mut page, Vec::new()) == egui::CursorIcon::PointingHand
        }).expect("a switch");
        let click = |page: &mut Page| {
            for pressed in [true, false] {
                frame(page, vec![egui::Event::PointerButton { pos: switch, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }]);
            }
            asked.try_iter().filter_map(|ask| if let Ask::Mark(account, admin) = ask { Some((account, admin)) } else { None }).collect::<Vec<_>>()
        };
        assert_eq!(click(&mut page), [], "armed, and nothing asked");
        assert_eq!(click(&mut page), [(5, true)]);
        page.kept = listed(true);
        assert_eq!(click(&mut page), [(5, false)]);
    }

    /// The door is looked at once by itself and again only as it is asked,
    /// and stands as the last answer says, whoever changed it meanwhile.
    #[test]
    fn the_door_stands_as_it_was_last_found() {
        let live = std::sync::Arc::new(std::sync::Mutex::new((true, 0)));
        let mut door = Door::new({
            let live = live.clone();
            move |ask| {
                let mut live = live.lock().unwrap();
                live.1 += 1;
                live.0 = ask.unwrap_or(live.0);
                Ok(live.0)
            }
        });
        let settle = |door: &mut Door| {
            let since = Instant::now();
            door.keep_up();
            while door.asked.is_some() {
                assert!(since.elapsed() < Duration::from_secs(10), "it is answered");
                std::thread::sleep(Duration::from_millis(1));
                door.keep_up();
            }
            door.stands.clone()
        };
        assert_eq!(settle(&mut door), Some(Ok(true)));
        assert!(door.flash().is_some() && !door.may_look(), "it flashes as it is found, and is not looked at again at once");
        live.lock().unwrap().0 = false;
        assert_eq!(settle(&mut door), Some(Ok(true)), "changed elsewhere, and not looked at");
        door.ask(None);
        assert_eq!(settle(&mut door), Some(Ok(false)));
        door.ask(Some(true));
        door.looked = None;
        assert!(door.asked.is_some() && !door.may_look(), "nothing more is asked until that is answered");
        assert_eq!(settle(&mut door), Some(Ok(true)));
        assert!(door.may_look());
        assert_eq!(*live.lock().unwrap(), (true, 3));
    }

    #[test]
    fn how_long_ago_is_said_in_its_largest_measure() {
        const MINUTE: i64 = 60_000;
        for (since, says) in [(-5, "just now"), (59_999, "just now"), (MINUTE, "1 minute ago"), (59 * MINUTE, "59 minutes ago"), (60 * MINUTE, "1 hour ago"), (47 * 60 * MINUTE, "1 day ago"), (30 * 24 * 60 * MINUTE, "30 days ago")] {
            assert_eq!(ago(since), says);
        }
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
        assert!(rows.settings.contains(&(setting.id(), 7)));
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
