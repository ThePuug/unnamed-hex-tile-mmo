//! The admin console: a program of its own, apart from the dev console a
//! client draws over the game, and the one thing that starts a server
//! (`child`). It has first a page for the server's control, its settings
//! as the store keeps them, the server itself and the launching of a
//! client (`control`), then one for the players, what each has come to and
//! what may be changed of them (`players`),
//! and then one for each process publishing metrics to
//! its kind's multicast group (`common::metrics`),
//! switched with a click on the strip at the top. The console is driven
//! by the mouse alone, but for a setting's value being typed.
//! A process's page is panels (`panel`): a summary of them all, and one
//! opened onto its detail by a click and closed again by another.
//! Processes of one
//! kind share a group, and each is told apart by the address it sends
//! from: every client running gets a page of its own, numbered in the
//! order first heard, and loses it once silent for `FORGET`. Every source
//! is heard whichever page shows, so a page switched to has its history.

mod child;
mod client;
mod feed;
mod panel;
mod players;
mod server;
mod control;
mod widgets;

use std::{
    net::{SocketAddr, SocketAddrV4},
    sync::mpsc,
    time::Duration,
};

use eframe::egui;

use common::metrics::{self, MetricsPacket};
use feed::Feed;
use widgets::*;

/// What kind of process a page shows, in the strip's order.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Server,
    Client,
}

impl Kind {
    const ALL: [Kind; 2] = [Kind::Server, Kind::Client];

    fn label(self) -> &'static str {
        match self {
            Kind::Server => "SERVER",
            Kind::Client => "CLIENT",
        }
    }

    fn group(self) -> SocketAddrV4 {
        match self {
            Kind::Server => metrics::SERVER_GROUP,
            Kind::Client => metrics::CLIENT_GROUP,
        }
    }

    /// The topic this kind publishes every time, whose clock the status
    /// line reads: that of a metric it never goes without.
    fn clock_topic(self) -> &'static str {
        match self {
            Kind::Server => metrics::server::TICK_COUNT.topic,
            Kind::Client => metrics::client::FPS.topic,
        }
    }

    /// Its page's panels, the budget its timers are judged against, and
    /// every metric it declares.
    fn page(self) -> (&'static [panel::Panel], &'static panel::Budget, &'static [&'static metrics::Metric]) {
        match self {
            Kind::Server => (server::PANELS, &server::BUDGET, metrics::server::ALL),
            Kind::Client => (client::PANELS, &client::BUDGET, metrics::client::ALL),
        }
    }
}

/// How long a process may go unheard before its page goes.
const FORGET: Duration = Duration::from_secs(30);

/// The console's size: three columns of the client page, whose timings
/// column is the tallest of any page.
const WINDOW: [f32; 2] = [1515.0, 680.0];

fn main() -> eframe::Result {
    // The server's lines share this stderr, so the console's are written as
    // Bevy writes those. Set directly: `init` would also take every `log`
    // line of eframe's and wgpu's.
    tracing::subscriber::set_global_default(tracing_subscriber::fmt().with_writer(std::io::stderr).finish()).ok();

    let (tx, rx) = mpsc::channel::<(Kind, SocketAddr, MetricsPacket)>();
    for kind in Kind::ALL {
        let tx = tx.clone();
        std::thread::spawn(move || listen(kind, tx));
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size(WINDOW).with_resizable(false).with_maximize_button(false),
        ..Default::default()
    };
    eframe::run_native(
        "Console",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            load_fonts(&cc.egui_ctx);
            Ok(Box::new(Console { rx, sources: Vec::new(), shown: Shown::Control, open: [None; Kind::ALL.len()], control: control::Page::new(), server: child::Server::default(), clients: child::Clients::default(), char_width: None, row_height: None }))
        }),
    )
}

/// Hears `kind`'s group for as long as the console runs, each packet
/// passed on with the address it came from.
fn listen(kind: Kind, tx: mpsc::Sender<(Kind, SocketAddr, MetricsPacket)>) {
    let group = kind.group();
    let socket = match metrics::subscriber(group) {
        Ok(socket) => socket,
        Err(e) => {
            tracing::warn!("cannot join {group}: {e}");
            return;
        }
    };
    socket.set_read_timeout(Some(Duration::from_secs(1))).ok();
    let mut buf = [0u8; 65536];
    loop {
        let Ok((n, sender)) = socket.recv_from(&mut buf) else { continue };
        let Some(packet) = MetricsPacket::decode(&buf[..n]) else { continue };
        if tx.send((kind, sender, packet)).is_err() {
            return;
        }
    }
}

/// One process heard: its kind, the address it sends from, its number
/// among its kind (1 for the first), and what it published.
struct Source {
    kind: Kind,
    sender: SocketAddr,
    number: usize,
    feed: Feed,
}

impl Source {
    fn label(&self) -> String {
        if self.number == 1 { self.kind.label().to_string() } else { format!("{} {}", self.kind.label(), self.number) }
    }
}

/// The page up: a source, the server's control, or its players.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    Source(SocketAddr),
    Control,
    Players,
}

struct Console {
    rx: mpsc::Receiver<(Kind, SocketAddr, MetricsPacket)>,
    sources: Vec<Source>,
    shown: Shown,
    /// The panel open on each kind's pages, none on its summary: every
    /// client's page opens onto the same one.
    open: [Option<usize>; Kind::ALL.len()],
    control: control::Page,
    server: child::Server,
    clients: child::Clients,
    char_width: Option<f32>,
    row_height: Option<f32>,
}

impl Console {
    fn hear(&mut self, kind: Kind, sender: SocketAddr, packet: MetricsPacket) {
        let at = match self.sources.iter().position(|s| s.kind == kind && s.sender == sender) {
            Some(at) => at,
            None => {
                // The lowest number none of its kind holds now
                let number = (1..).find(|n| !self.sources.iter().any(|s| s.kind == kind && s.number == *n)).unwrap();
                self.sources.push(Source { kind, sender, number, feed: Feed::default() });
                self.sources.len() - 1
            }
        };
        self.sources[at].feed.hear(packet);
    }

    fn forget_silent(&mut self) {
        self.sources.retain(|s| s.feed.heard().is_some_and(|t| t.elapsed() < FORGET));
    }

    /// The pages in the strip's order: the control and the players; then
    /// each kind's sources by number. A kind none of whose processes is heard has no
    /// page.
    fn pages(&self) -> Vec<Shown> {
        let mut pages = vec![Shown::Control, Shown::Players];
        for kind in Kind::ALL {
            let mut ofkind: Vec<&Source> = self.sources.iter().filter(|s| s.kind == kind).collect();
            ofkind.sort_by_key(|s| s.number);
            pages.extend(ofkind.iter().map(|s| Shown::Source(s.sender)));
        }
        pages
    }

    fn source(&self, sender: SocketAddr) -> Option<&Source> {
        self.sources.iter().find(|s| s.sender == sender)
    }

    fn kind_of(&self, page: Shown) -> Option<Kind> {
        match page {
            Shown::Source(sender) => self.source(sender).map(|s| s.kind),
            Shown::Control | Shown::Players => None,
        }
    }

    fn label(&self, page: Shown) -> String {
        match page {
            Shown::Source(sender) => self.source(sender).map_or_else(String::new, Source::label),
            Shown::Control => "CONTROL".to_string(),
            Shown::Players => "PLAYERS".to_string(),
        }
    }

    /// Keeps the page shown while it is in the strip; once it is gone, the
    /// first page of the same kind, else the strip's first.
    fn settle(&mut self, before: Option<Kind>) {
        let pages = self.pages();
        if pages.contains(&self.shown) {
            return;
        }
        self.shown = pages.iter().copied().find(|&p| self.kind_of(p) == before).unwrap_or(pages[0]);
    }

    /// The strip of pages: the control and the players first, in the colour
    /// of what changes the server where a process's page only reads it; then
    /// each process's, lit while it shows; and at the right edge the
    /// shown page's state.
    fn status(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for page in self.pages() {
                let lit = page == self.shown;
                let text = format!("{}{}{} ", if lit { "[" } else { " " }, self.label(page), if lit { "]" } else { " " });
                let color = match (lit, page) {
                    (true, Shown::Control | Shown::Players) => COLOR_CONTROL,
                    (false, Shown::Control | Shown::Players) => COLOR_CONTROL_DIM,
                    (true, _) => COLOR_NORMAL,
                    (false, _) => COLOR_DIM,
                };
                if button(ui, &text, color) {
                    self.shown = page;
                }
            }
            // Laid from the right edge leftward: the first is rightmost.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.state(ui);
            });
        });
    }

    /// The shown page's state, laid from the right, a gap between its
    /// parts: whether what it reads answers, a source's clock and how long
    /// since it was heard, and where it is, a source's address or the
    /// store the other pages change.
    fn state(&self, ui: &mut egui::Ui) {
        let Shown::Source(sender) = self.shown else {
            let (text, color) = self.control.status();
            ui.label(colored_mono(&control::store_address(), COLOR_BORDER));
            gap(ui);
            ui.label(colored_mono(text, color));
            return;
        };
        let Some(source) = self.source(sender) else { return };
        ui.label(colored_mono(&source.sender.to_string(), COLOR_BORDER));
        if let Some(heard) = source.feed.heard() {
            let ago = heard.elapsed().as_secs_f64();
            gap(ui);
            ui.label(colored_mono(&format!("{ago:.0}s"), if ago < 4.0 { COLOR_DIM } else { COLOR_CRITICAL }));
        }
        let (secs, _) = source.feed.clock(source.kind.clock_topic());
        gap(ui);
        ui.label(colored_mono(
            &format!("T+ {:02}:{:02}:{:02}", (secs / 3600.0) as u64, ((secs % 3600.0) / 60.0) as u64, (secs % 60.0) as u64),
            COLOR_DIM,
        ));
        gap(ui);
        if source.feed.is_live() {
            ui.label(colored_mono("CONNECTED", COLOR_NORMAL));
        } else {
            ui.label(colored_mono("NO SIGNAL", COLOR_CRITICAL));
        }
    }
}

/// The space between two parts of the strip: three characters, laid as
/// space and never as blanks in a label's text, which the row laid from
/// the right did not show.
fn gap(ui: &mut egui::Ui) {
    let character = ui.fonts(|fonts| fonts.glyph_width(&mono_font(), '0'));
    ui.add_space(3.0 * character);
}

/// What the whole of a page stands in.
fn frame() -> egui::Frame {
    egui::Frame::NONE.fill(COLOR_BG).inner_margin(8.0)
}

impl eframe::App for Console {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let before = self.kind_of(self.shown);
        while let Ok((kind, sender, packet)) = self.rx.try_recv() {
            self.hear(kind, sender, packet);
        }
        self.forget_silent();
        self.settle(before);
        // The next is started as the one stopping goes, whatever page shows
        self.server.state();
        ctx.request_repaint_after(Duration::from_millis(250));

        egui::CentralPanel::default().frame(frame()).show(ctx, |ui| {
            let font = mono_font();
            let cw = *self.char_width.get_or_insert_with(|| ui.fonts(|f| f.glyph_width(&font, '0')));
            let rh = *self.row_height.get_or_insert_with(|| ui.fonts(|f| f.row_height(&font)));

            self.status(ui);
            ui.add_space(4.0);

            let Some(source) = (match self.shown {
                Shown::Source(sender) => self.sources.iter().find(|s| s.sender == sender),
                Shown::Control | Shown::Players => None,
            }) else {
                if self.shown == Shown::Players {
                    self.control.draw_players(ui);
                } else {
                    self.control.draw(ui, &mut self.server, &mut self.clients);
                }
                return;
            };
            let (panels, budget, declared) = source.kind.page();
            let (_, interval) = source.feed.clock(source.kind.clock_topic());
            let view = panel::View { feed: &source.feed, declared, cw, rh, interval, budget };
            panel::draw(ui, panels, &mut self.open[source.kind as usize], &view);
        });
    }
}
