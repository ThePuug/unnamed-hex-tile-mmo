//! The player on a phone held upright: three pages — what plays, the
//! queue, and what to choose — turned to from a bar at the foot, and the
//! lists, the seed's keys and the credits as sheets that rise over them.
//! Until the sampled banks are held a banner over every page offers them,
//! and one press fetches them.
//! What a finger presses is 44 points or more either way.

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::emath::TSTransform;
use eframe::egui::layers::ShapeIdx;
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Galley, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, UiBuilder, Vec2};
use music::band;
use music::banks::{folder, RELEASE_SIZE, UNPACKED_SIZE};
use music::fetch::held;
use music::pieces::{Setting, Style, TRACKS};
use music::render::SAMPLE_RATE;
use music::SEEDS;

use crate::banks::Install;
use crate::player::{Player, Take, Variation};
use crate::theme::*;
use crate::ui::{credits_entries, setting_label};

/// The least a page is laid out for: a smaller screen shows it smaller.
pub const LEAST: Vec2 = vec2(412.0, 740.0);

/// The widest a page is laid out: past it the page stands in the middle.
const WIDEST: f32 = 560.0;

/// The bar at the foot, and its mark on the page open.
const DOCK: Color32 = Color32::from_rgb(0x1A, 0x1D, 0x22);
const MARK: Color32 = Color32::from_rgb(0x3A, 0x34, 0x24);

const SIDE: f32 = 20.0;
const HEAD_H: f32 = 60.0;
const BAR_H: f32 = 76.0;
const SHEET_HEAD_H: f32 = 60.0;

/// Where the playhead stands in the roll.
const PLAYHEAD_X: f32 = 110.0;

const QUEUE_ROW_H: f32 = 84.0;

const BANNER_H: f32 = 72.0;

/// The height a page needs to say the whole of what plays.
const ROOMY: f32 = 560.0;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Playing,
    Queue,
    Choose,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sheet {
    Band,
    Style,
    Track,
    Setting,
    /// The seed's keys; `fresh` while the next digit begins a new seed.
    Seed { fresh: bool },
    Credits,
    /// The whole of what is said of the play and of its band.
    About,
}

/// Which page is open, and what has risen over it.
#[derive(Default)]
pub struct Phone {
    page: Page,
    sheet: Option<Sheet>,
    /// Whether the banks this player plays on are held, once looked for.
    held: Option<bool>,
}

/// A line of a list: what it is, what is said of it, and whether it is the
/// one chosen.
struct Entry {
    name: String,
    about: String,
    on: bool,
}

impl Phone {
    /// Whether there is nothing to go back from: the first page, and nothing
    /// risen over it.
    pub fn first(&self) -> bool {
        self.page == Page::Playing && self.sheet.is_none()
    }

    /// Puts away what has risen, else turns to the first page.
    pub fn back(&mut self) {
        if self.sheet.take().is_none() {
            self.page = Page::Playing;
        }
    }

    /// Draws the player into `free`, the part of the screen the system's
    /// bars leave.
    pub fn show(&mut self, ctx: &egui::Context, free: Rect, player: &mut Player) {
        let moving = player.playing || player.installing() || player.busy.lock().unwrap().is_some();
        ctx.request_repaint_after(Duration::from_millis(if moving { 33 } else { 250 }));
        let free = Rect::from_center_size(free.center(), vec2(free.width().min(WIDEST), free.height()));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(INK)).show(ctx, |ui| {
            let head = Rect::from_min_size(free.min, vec2(free.width(), HEAD_H));
            let bar = Rect::from_min_max(pos2(free.left(), free.bottom() - BAR_H), free.max);
            self.head(ui, head);
            let mut page = Rect::from_min_max(pos2(free.left() + SIDE, head.bottom()), pos2(free.right() - SIDE, bar.top() - 14.0));
            // Looked for again once an install is over, and not in every
            // frame.
            if player.install.is_some() {
                self.held = None;
            }
            if player.install.is_some() || !*self.held.get_or_insert_with(|| folder().is_some_and(|f| held(&f))) {
                let banner = Rect::from_min_size(page.min, vec2(page.width(), BANNER_H));
                banks_banner(ui, banner, player);
                page.min.y = banner.bottom() + 10.0;
            }
            let ui_page = &mut ui.new_child(UiBuilder::new().max_rect(page));
            ui_page.spacing_mut().item_spacing = Vec2::ZERO;
            match self.page {
                Page::Playing => self.playing(ui_page, player),
                Page::Queue => self.queue(ui_page, player),
                Page::Choose => self.choose(ui_page, player),
            }
            self.bar(ui, bar, player.queue.len());
        });
        self.rise(ctx, free, player);
    }

    fn head(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let heading = match self.page {
            Page::Playing => "NOW PLAYING",
            Page::Queue => "QUEUE",
            Page::Choose => "WHAT TO PLAY",
        };
        let heading = ui.painter().layout_job(caps(heading, 12.0));
        ui.painter().galley(pos2(rect.left() + SIDE, rect.center().y - heading.size().y / 2.0), heading, MUTED);
        let credits = Rect::from_min_size(pos2(rect.right() - SIDE - 92.0, rect.center().y - 22.0), vec2(92.0, 44.0));
        if pill(ui, credits, "credits", "Credits").clicked() {
            self.sheet = Some(Sheet::Credits);
        }
    }

    /// The pages, the one open marked, the queue with how many wait in it.
    fn bar(&mut self, ui: &mut egui::Ui, rect: Rect, queued: usize) {
        let screen = ui.ctx().screen_rect();
        ui.painter().rect_filled(Rect::from_min_max(pos2(screen.left(), rect.top()), screen.max), 0.0, DOCK);
        ui.painter().rect_filled(Rect::from_min_size(pos2(screen.left(), rect.top()), vec2(screen.width(), 1.0)), 0.0, RULE);
        let w = rect.width() / 3.0;
        for (k, (page, name)) in [(Page::Playing, "Playing"), (Page::Queue, "Queue"), (Page::Choose, "Choose")].into_iter().enumerate() {
            let cell = Rect::from_min_size(rect.min + vec2(k as f32 * w, 0.0), vec2(w, rect.height()));
            if hit(ui, cell, name).clicked() {
                self.page = page;
            }
            let on = self.page == page;
            let ink = if on { PARCHMENT } else { MUTED };
            let c = pos2(cell.center().x, cell.top() + 28.0);
            let p = ui.painter();
            if on {
                p.rect_filled(Rect::from_center_size(c, vec2(64.0, 34.0)), 17.0, MARK);
            }
            page_sign(p, c, page, ink);
            p.text(pos2(c.x, cell.top() + 58.0), Align2::CENTER_CENTER, name, mono(13.0), ink);
            if page == Page::Queue && queued > 0 {
                let badge = c + vec2(17.0, -8.0);
                p.circle_filled(badge, 9.0, LAMP);
                p.text(badge, Align2::CENTER_CENTER, queued.to_string(), mono(11.0), INK);
            }
        }
    }

    /// What plays, its sheet, the time bar and the transport, and at the
    /// foot what comes next.
    fn playing(&mut self, ui: &mut egui::Ui, player: &mut Player) {
        let all = ui.max_rect();
        let next = Rect::from_min_max(pos2(all.left(), all.bottom() - 64.0), all.max);
        let transport = Rect::from_min_max(pos2(all.left(), next.top() - 18.0 - 76.0), pos2(all.right(), next.top() - 18.0));
        let time = Rect::from_min_max(pos2(all.left(), transport.top() - 10.0 - 44.0), pos2(all.right(), transport.top() - 10.0));
        let clock_y = time.top() - 2.0;

        let what = &mut ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(all.min, pos2(all.right(), clock_y))));
        if now_playing(what, player, if all.height() < ROOMY { 2 } else { 4 }) {
            self.sheet = Some(Sheet::About);
        }
        let top = what.min_rect().bottom() + 6.0;

        let take = player.current().and_then(|v| v.take.clone());
        let strip = Rect::from_min_size(pos2(all.left(), top), vec2(all.width(), if take.is_some() { 44.0 } else { 6.0 }));
        if let Some(t) = &take {
            let ui = &mut ui.new_child(UiBuilder::new().max_rect(strip).layout(egui::Layout::left_to_right(egui::Align::Center)));
            player.parts(ui, t, 14.0, 44.0);
        }
        let roll = Rect::from_min_max(strip.left_bottom(), pos2(all.right(), clock_y - 22.0));
        player.roll(&mut ui.new_child(UiBuilder::new().max_rect(roll)), roll.height(), PLAYHEAD_X);

        let total = take.as_ref().map_or(0.0, |t| t.audio.len() as f64 / SAMPLE_RATE as f64);
        let at = player.position().min(total);
        let p = ui.painter();
        if player.current().is_some() {
            let (text, ink) = player.whereabouts(take.as_deref(), at);
            p.text(pos2(all.left(), clock_y), Align2::LEFT_CENTER, text, mono(13.0), ink);
        }
        p.text(pos2(all.right(), clock_y), Align2::RIGHT_CENTER, format!("{} / {}", clock(at), clock(total)), mono(13.0), MUTED);
        ui.allocate_new_ui(UiBuilder::new().max_rect(time), |ui| player.timeline(ui, take.as_deref(), total, at, time.height()));

        let sizes = [52.0, 56.0, 76.0, 56.0, 52.0];
        let gap = (all.width() - sizes.iter().sum::<f32>()) / 6.0;
        let mut x = all.left() + gap;
        let mut place = |w: f32| {
            let r = Rect::from_min_size(pos2(x, transport.center().y - w / 2.0), vec2(w, w));
            x += w + gap;
            r
        };
        let [repeat, previous, play, following, autoplay] = sizes.map(&mut place);
        if round(ui, repeat, "repeat", Glyph::Repeat, player.repeat, 1.25).clicked() {
            player.repeat = !player.repeat;
        }
        if round(ui, previous, "previous", Glyph::Previous, false, 1.35).clicked() {
            player.previous();
        }
        if round(ui, play, "play", if player.playing { Glyph::Pause } else { Glyph::Play }, true, 1.6).clicked() {
            player.toggle_play();
        }
        if round(ui, following, "next", Glyph::Next, false, 1.35).clicked() {
            player.next();
        }
        if round(ui, autoplay, "autoplay", Glyph::Autoplay, player.autoplay, 1.25).clicked() {
            player.autoplay = !player.autoplay;
        }

        let card = hit(ui, next, "up next");
        let (heading, line, dot) = match player.following() {
            Some(v) => (if player.queue.is_empty() { "UP NEXT · AUTOPLAY" } else { "UP NEXT" }, named(v), player.state(v).0),
            None => ("UP NEXT", "nothing: the player stops".to_string(), DOT),
        };
        let p = ui.painter();
        p.rect_filled(next, 10.0, if card.is_pointer_button_down_on() { RULE } else { DOCK });
        p.rect_stroke(next, 10.0, Stroke::new(1.0_f32, RULE), StrokeKind::Inside);
        p.circle_filled(pos2(next.left() + 18.0, next.center().y), 4.0, dot);
        p.galley(pos2(next.left() + 34.0, next.top() + 12.0), p.layout_job(caps(heading, 11.0)), MUTED);
        let mut job = LayoutJob::default();
        run(&mut job, &line, 14.0, PARCHMENT);
        p.galley(pos2(next.left() + 34.0, next.top() + 32.0), fit(p, job, next.width() - 34.0 - 40.0), PARCHMENT);
        onward(p, pos2(next.right() - 20.0, next.center().y));
        if card.clicked() {
            self.page = Page::Queue;
        }
    }

    /// The queue, each play moved or taken out; under it what the composer
    /// plays when it runs out.
    fn queue(&mut self, ui: &mut egui::Ui, player: &mut Player) {
        let all = ui.max_rect();
        let count = match player.queue.len() {
            0 => "Nothing queued".to_string(),
            1 => "1 play".to_string(),
            n => format!("{n} plays"),
        };
        ui.painter().text(all.left_top() + vec2(0.0, 22.0), Align2::LEFT_CENTER, count, display(32.0), PARCHMENT);
        if !player.queue.is_empty() && pill(ui, Rect::from_min_size(pos2(all.right() - 76.0, all.top()), vec2(76.0, 44.0)), "clear", "Clear").clicked() {
            player.queue.clear();
        }

        let choose = Rect::from_min_max(pos2(all.left(), all.bottom() - 52.0), all.max);
        let after = Rect::from_min_max(pos2(all.left(), choose.top() - 14.0 - 72.0), pos2(all.right(), choose.top() - 14.0));
        let heading = ui.painter().layout_job(caps("WHEN THE QUEUE RUNS OUT", 11.0));
        ui.painter().galley(pos2(all.left(), after.top() - 26.0), heading, MUTED);

        let list = Rect::from_min_max(pos2(all.left(), all.top() + 58.0), pos2(all.right(), after.top() - 40.0));
        let mut moved = None;
        let mut dropped = None;
        ui.allocate_new_ui(UiBuilder::new().max_rect(list), |ui| {
            egui::ScrollArea::vertical().id_salt("queue").auto_shrink([false, false]).show(ui, |ui| {
                if player.queue.is_empty() {
                    ui.add(egui::Label::new(RichText::new("What you add from Choose waits here, and plays in order.").font(mono(14.0)).color(MUTED).line_height(Some(22.0))).selectable(false).wrap());
                }
                for (i, v) in player.queue.iter().enumerate() {
                    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), QUEUE_ROW_H), Sense::hover());
                    // Only the head is rendered ahead; the rest wait.
                    let (dot, state) = if i == 0 { player.state(v) } else { (DOT, "waiting") };
                    let buttons = row.right() - 4.0 - 3.0 * 44.0;
                    let left = row.left() + 38.0;
                    let p = ui.painter();
                    p.rect_filled(row, 10.0, PANEL);
                    p.text(pos2(row.left() + 14.0, row.top() + 20.0), Align2::LEFT_CENTER, (i + 1).to_string(), mono(14.0), MUTED);
                    let line = |y: f32, x: f32, text: String, size: f32, ink: Color32| {
                        let mut job = LayoutJob::default();
                        run(&mut job, &text, size, ink);
                        let line = fit(p, job, buttons - 4.0 - x);
                        p.galley(pos2(x, row.top() + y - line.size().y / 2.0), line, ink);
                    };
                    line(20.0, left, title(TRACKS[v.piece].name), 15.0, PARCHMENT);
                    line(42.0, left, v.band.name.to_string(), 13.0, MUTED);
                    p.circle_filled(pos2(left + 4.0, row.top() + 63.0), 4.0, dot);
                    line(63.0, left + 14.0, format!("{state} · {}", v.seed), 13.0, MUTED);
                    let cell = |k: f32| Rect::from_min_size(pos2(buttons + k * 44.0, row.center().y - 22.0), vec2(44.0, 44.0));
                    if icon(ui, cell(0.0), ("up", i), 1.6, |p, c, ink| chevron(p, c, true, ink)).clicked() && i > 0 {
                        moved = Some((i, i - 1));
                    }
                    if icon(ui, cell(1.0), ("down", i), 1.6, |p, c, ink| chevron(p, c, false, ink)).clicked() && i + 1 < player.queue.len() {
                        moved = Some((i, i + 1));
                    }
                    if icon(ui, cell(2.0), ("drop", i), 1.5, cross).clicked() {
                        dropped = Some(i);
                    }
                    ui.add_space(8.0);
                }
            });
        });
        if let Some((a, b)) = moved {
            player.queue.swap(a, b);
        }
        if let Some(i) = dropped {
            player.queue.remove(i);
        }

        // Autoplay's switch, what it plays next, and the die that draws
        // another.
        let toggle = hit(ui, after, "autoplay");
        let rollable = player.autoplay && player.composed.is_some();
        let then = match &player.composed {
            Some(v) if player.autoplay => format!("then {}", named(v)),
            _ => "the player stops".to_string(),
        };
        let p = ui.painter();
        p.rect_filled(after, 10.0, if toggle.is_pointer_button_down_on() { RULE } else { PANEL });
        let slot = Rect::from_center_size(pos2(after.left() + 38.0, after.center().y), vec2(48.0, 28.0));
        p.rect_filled(slot, 14.0, if player.autoplay { LAMP } else { EDGE });
        let knob = if player.autoplay { slot.right() - 14.0 } else { slot.left() + 14.0 };
        p.circle_filled(pos2(knob, slot.center().y), 10.0, if player.autoplay { INK } else { MUTED });
        p.text(pos2(after.left() + 76.0, after.top() + 24.0), Align2::LEFT_CENTER, "Autoplay", mono(15.0), PARCHMENT);
        let mut job = LayoutJob::default();
        run(&mut job, &then, 13.0, MUTED);
        let line = fit(p, job, after.width() - 76.0 - if rollable { 60.0 } else { 14.0 });
        p.galley(pos2(after.left() + 76.0, after.top() + 40.0), line, MUTED);
        if toggle.clicked() {
            player.autoplay = !player.autoplay;
        }
        if rollable && icon(ui, Rect::from_center_size(pos2(after.right() - 30.0, after.center().y), vec2(48.0, 48.0)), "roll", 1.5, die).clicked() {
            player.selected();
        }

        if wide(ui, choose, "choose", "Choose a play", true, true).clicked() {
            self.page = Page::Choose;
        }
    }

    /// What to play — the band, the style, the track, the setting, the
    /// seed — each with its lock, what autoplay keeps; and played now or
    /// added to the queue.
    fn choose(&mut self, ui: &mut egui::Ui, player: &mut Player) {
        let all = ui.max_rect();
        let setting = player.chosen_setting();
        let track = player.track.map(|t| title(TRACKS[t].name));
        let seed = player.typed_seed().map(|_| player.seed.clone());
        let mut locks = player.locks;
        let fields = [
            ("BAND", player.band.map(|b| b.name), Sheet::Band, &mut locks.band),
            ("STYLE", player.style.map(Style::name), Sheet::Style, &mut locks.style),
            ("TRACK", track.as_deref(), Sheet::Track, &mut locks.track),
            ("SETTING", Some(setting_label(setting)), Sheet::Setting, &mut locks.setting),
            ("SEED", seed.as_deref(), Sheet::Seed { fresh: true }, &mut locks.seed),
        ];
        let mut y = all.top();
        for (label, value, sheet, locked) in fields {
            let field = Rect::from_min_size(pos2(all.left(), y), vec2(all.width() - 56.0, 64.0));
            let lock = Rect::from_min_size(pos2(all.right() - 48.0, y + 8.0), vec2(48.0, 48.0));
            let press = hit(ui, field, label);
            let p = ui.painter();
            p.rect_filled(field, 10.0, if press.is_pointer_button_down_on() { RULE } else { PANEL });
            p.rect_stroke(field, 10.0, Stroke::new(1.0_f32, EDGE), StrokeKind::Inside);
            p.galley(field.min + vec2(16.0, 11.0), p.layout_job(caps(label, 11.0)), MUTED);
            let ink = if value.is_some() { PARCHMENT } else { MUTED };
            let mut job = LayoutJob::default();
            run(&mut job, value.unwrap_or("choose"), 16.0, ink);
            p.galley(field.min + vec2(16.0, 31.0), fit(p, job, field.width() - 16.0 - 40.0), ink);
            larger(ui, field.right_center() - vec2(22.0, 0.0), 1.5, |ui| chevron(ui.painter(), field.right_center() - vec2(22.0, 0.0), false, MUTED));
            if press.clicked() {
                self.sheet = Some(sheet);
            }
            larger(ui, lock.center(), 1.5, |ui| lock_button(ui, lock.shrink(12.0), &format!("{label} padlock"), *locked));
            if hit(ui, lock, (label, "lock")).clicked() {
                *locked = !*locked;
            }
            y += 64.0 + 10.0;
        }
        if locks != player.locks {
            player.locks = locks;
            player.selected();
        }

        // A band out of the track's style plays, untested.
        let note = match player.band.zip(player.track).filter(|(b, t)| b.style != TRACKS[*t].style) {
            Some((band, track)) => format!("A {} band on a {} track: out of its style, untested.", band.style.name(), TRACKS[track].style.name()),
            None => "Autoplay keeps what is locked and draws the rest.".to_string(),
        };
        let note = ui.painter().layout(note, mono(13.0), MUTED, all.width());
        ui.painter().galley(pos2(all.left(), y + 4.0), note, MUTED);

        let half = (all.width() - 12.0) / 2.0;
        let now = Rect::from_min_size(pos2(all.left(), all.bottom() - 56.0), vec2(half, 56.0));
        let add = now.translate(vec2(half + 12.0, 0.0));
        let chosen = player.band.zip(player.track).zip(player.typed_seed());
        let now = wide(ui, now, "play now", "Play now", true, chosen.is_some());
        let add = wide(ui, add, "add", "Add to queue", false, chosen.is_some());
        if let Some(((band, track), seed)) = chosen {
            if now.clicked() {
                player.play_now(track, band, setting, seed);
                self.page = Page::Playing;
            }
            if add.clicked() {
                player.enqueue(track, band, setting, seed);
            }
        }
    }

    /// The sheet risen, if any, over the page dimmed behind it: a press on
    /// the page or on its cross puts it away, as choosing from it does.
    fn rise(&mut self, ctx: &egui::Context, free: Rect, player: &mut Player) {
        let Some(sheet) = self.sheet else { return };
        let width = free.width() - 2.0 * SIDE;
        let most = free.height() * 0.85;
        let away = match sheet {
            Sheet::Band => {
                let styles = player.style.into_iter().chain(Style::ALL.into_iter().filter(|s| Some(*s) != player.style));
                let bands: Vec<_> = styles.flat_map(band::of_style).collect();
                let entries = bands.iter().map(|b| Entry { name: b.name.to_string(), about: format!("{}: {}", b.style.name(), b.about), on: Some(*b) == player.band }).collect();
                let (picked, away) = list(ctx, free, "BAND", entries, width, most);
                if let Some(i) = picked {
                    player.band = Some(bands[i]);
                    player.selected();
                }
                away
            }
            Sheet::Style => {
                let styles: Vec<Style> = Style::ALL.into_iter().collect();
                let entries = styles.iter().map(|s| Entry { name: s.name().to_string(), about: String::new(), on: Some(*s) == player.style }).collect();
                let (picked, away) = list(ctx, free, "STYLE", entries, width, most);
                if let Some(i) = picked {
                    player.choose_style(styles[i]);
                }
                away
            }
            Sheet::Track => {
                let tracks: Vec<usize> = (0..TRACKS.len()).filter(|i| player.style.is_none_or(|s| s == TRACKS[*i].style)).collect();
                let entries = tracks
                    .iter()
                    .map(|i| {
                        let made: Vec<&str> = TRACKS[*i].settings.iter().map(|s| s.name()).collect();
                        let about = if made.is_empty() { TRACKS[*i].style.name().to_string() } else { format!("{}, for {}", TRACKS[*i].style.name(), made.join(" and ")) };
                        Entry { name: title(TRACKS[*i].name), about, on: Some(*i) == player.track }
                    })
                    .collect();
                let (picked, away) = list(ctx, free, "TRACK", entries, width, most);
                if let Some(i) = picked {
                    player.choose_track(tracks[i]);
                }
                away
            }
            Sheet::Setting => {
                let (settings, taken) = (player.settings(), player.chosen_setting());
                let entries = settings.iter().map(|s| Entry { name: setting_label(*s).to_string(), about: String::new(), on: *s == taken }).collect();
                let (picked, away) = list(ctx, free, "SETTING", entries, width, most);
                if let Some(i) = picked {
                    player.setting = settings[i];
                    player.selected();
                }
                away
            }
            Sheet::Seed { mut fresh } => {
                let before = player.seed.clone();
                let mut done = false;
                let away = risen(ctx, free, "SEED", PAD_H, |ui| done = pad(ui, player, &mut fresh));
                if player.seed != before && player.locks.seed {
                    player.selected();
                }
                self.sheet = Some(Sheet::Seed { fresh });
                away || done
            }
            Sheet::About => match player.current().and_then(|v| Some((v, v.take.as_ref()?))) {
                Some((v, take)) => about(ctx, free, v, take, width, most),
                None => true,
            },
            Sheet::Credits => risen(ctx, free, "CREDITS", most, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    if let Some((text, ink)) = player.banks_state() {
                        pool_heading(ui, "sound banks");
                        egui::Frame::new().inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| ui.label(RichText::new(text).font(mono(14.0)).color(ink)));
                    }
                    credits_entries(ui, 14.0);
                });
            }),
        };
        if away {
            self.sheet = None;
        }
    }
}

/// What plays: its name, who plays it and where, its seed, where it came
/// from and how long it took to render; what it drew, and as many lines of
/// its summary as `rows`; whether that was pressed, for the whole of it.
/// Before the first play, how to start one. Over it, anything wrong with the
/// sound.
fn now_playing(ui: &mut egui::Ui, player: &Player, rows: usize) -> bool {
    let width = ui.available_width();
    let wrong = player.output_error.as_ref().map(|e| format!("audio output: {e}")).or_else(|| player.bank.as_ref().and_then(|b| b.as_ref().err()).map(|e| format!("SoundFont: {e}")));
    if let Some(e) = wrong {
        ui.add(egui::Label::new(RichText::new(e).font(mono(13.0)).color(ALERT)).wrap());
        ui.add_space(6.0);
    }
    let line = |ui: &mut egui::Ui, job: LayoutJob, gap: f32| {
        let galley = fit(ui.painter(), job, width);
        let (rect, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
        ui.painter().galley(rect.min, galley, PARCHMENT);
        ui.add_space(gap);
    };
    let text = |ui: &mut egui::Ui, text: &str, rows: usize| -> bool {
        let mut job = LayoutJob::default();
        job.append(text, 0.0, egui::TextFormat { font_id: mono(13.0), color: MUTED, line_height: Some(20.0), ..Default::default() });
        job.wrap = TextWrapping { max_width: width, max_rows: rows, break_anywhere: false, overflow_character: Some('…') };
        let galley = ui.painter().layout_job(job);
        let (rect, press) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::click());
        if galley.elided {
            // There is more of it under this.
            let c = pos2(rect.right() - 6.0, rect.bottom() - 9.0);
            larger(ui, c, 1.6, |ui| chevron(ui.painter(), c, false, LAMP));
        }
        ui.painter().galley(rect.min, galley, MUTED);
        press.clicked()
    };
    let name = |text: String, color: Color32| LayoutJob::simple_singleline(text, display(36.0), color);
    let Some(v) = player.current() else {
        line(ui, name("Nothing playing".to_string(), MUTED), 6.0);
        text(ui, "Press play for the composer's draw, or choose what to play.", 2);
        return false;
    };
    line(ui, name(title(TRACKS[v.piece].name), PARCHMENT), 2.0);
    let mut job = LayoutJob::default();
    run(&mut job, v.band.name, 15.0, PARCHMENT);
    if v.setting != Setting::None {
        run(&mut job, &format!(" · in {}", v.setting.name()), 15.0, MUTED);
    }
    line(ui, job, 6.0);
    let mut job = LayoutJob::default();
    run(&mut job, &format!("seed {} · {}", v.seed, v.source.label().to_lowercase()), 13.0, MUTED);
    if let Some(t) = &v.take {
        run(&mut job, &format!(" · rendered in {:.1} s", t.took.as_secs_f32()), 13.0, MUTED);
    }
    line(ui, job, 8.0);
    match (&v.take, &v.failed) {
        (_, Some(e)) => {
            ui.add(egui::Label::new(RichText::new(e).font(mono(13.0)).color(ALERT)).wrap());
            false
        }
        (Some(t), None) => {
            let s = &t.score;
            let facts = [s.story.to_string(), s.key.name(), s.meter.label(), format!("{:.0} bpm", s.eighth_bpm / 2.0)];
            let mut job = LayoutJob::default();
            for (i, fact) in facts.iter().enumerate() {
                if i > 0 {
                    run(&mut job, " · ", 14.0, DOT);
                }
                run(&mut job, fact, 14.0, LAMP);
            }
            line(ui, job, 6.0);
            text(ui, &s.summary, rows)
        }
        (None, None) => {
            text(ui, player.state(v).1, 1);
            false
        }
    }
}

/// The banks offered, and what fetching them takes; pressed, how far it has
/// come; or why it stopped, and pressed again it goes on.
fn banks_banner(ui: &mut egui::Ui, rect: Rect, player: &mut Player) {
    let megabytes = |b: u64| b / 1_000_000;
    let (name, about, come) = match player.install.as_ref().map(|i| i.lock().unwrap()).as_deref() {
        None => ("Get the sampled banks".to_string(), format!("{RELEASE_SIZE} to download, {UNPACKED_SIZE} to keep"), None),
        Some(Install::Downloading { done, total }) => ("Downloading the banks".to_string(), format!("{} of {} MB", megabytes(*done), megabytes(*total)), Some(*done as f32 / (*total).max(1) as f32)),
        Some(Install::Unpacking { done, total }) => ("Unpacking the banks".to_string(), format!("{} of {} MB", megabytes(*done), megabytes(*total)), Some(*done as f32 / (*total).max(1) as f32)),
        Some(Install::Installed) => ("The banks are in".to_string(), "the next play is on them".to_string(), Some(1.0)),
        Some(Install::Failed(e)) if e.contains("failed to lookup address") => ("Stopped: press to go on".to_string(), "there is no connection".to_string(), None),
        // The reason stands last, after the address and the file.
        Some(Install::Failed(e)) => ("Stopped: press to go on".to_string(), e.rsplit(": ").next().unwrap_or(e).to_string(), None),
    };
    let press = hit(ui, rect, "banks");
    let p = ui.painter();
    p.rect_filled(rect, 10.0, if come.is_none() && press.is_pointer_button_down_on() { RULE } else { MARK });
    let room = rect.width() - 16.0 - 68.0;
    let line = |y: f32, text: String, size: f32, ink: Color32| {
        let mut job = LayoutJob::default();
        run(&mut job, &text, size, ink);
        let line = fit(p, job, room);
        p.galley(pos2(rect.left() + 16.0, rect.top() + y - line.size().y / 2.0), line, ink);
    };
    match come {
        Some(come) => {
            line(20.0, name, 15.0, PARCHMENT);
            line(41.0, about, 13.0, MUTED);
            p.text(pos2(rect.right() - 16.0, rect.top() + 20.0), Align2::RIGHT_CENTER, format!("{:.0}%", come * 100.0), mono(15.0), LAMP);
            let bar = Rect::from_min_size(pos2(rect.left() + 16.0, rect.bottom() - 15.0), vec2(rect.width() - 32.0, 5.0));
            p.rect_filled(bar, 2.5, RULE);
            p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * come, bar.height())), 2.5, LAMP);
        }
        None => {
            line(25.0, name, 15.0, PARCHMENT);
            line(48.0, about, 13.0, MUTED);
            let c = pos2(rect.right() - 36.0, rect.center().y);
            p.circle_filled(c, 22.0, LAMP);
            larger(ui, c, 1.3, |ui| down_into(ui.painter(), c, INK));
        }
    }
    if come.is_none() && press.clicked() {
        player.fetch_banks();
    }
}

/// A play in a line: its track and its band.
fn named(v: &Variation) -> String {
    format!("{} · {}", title(TRACKS[v.piece].name), v.band.name)
}

/// A sheet `height` high risen from the foot of `free`, headed `heading`;
/// whether it was put away.
fn risen(ctx: &egui::Context, free: Rect, heading: &str, height: f32, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new(("sheet", heading))).order(egui::Order::Foreground).fixed_pos(screen.min).constrain(false).show(ctx, |ui| {
        let page = ui.allocate_rect(screen, Sense::click());
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(158));
        let rect = Rect::from_min_max(pos2(free.left(), free.bottom() - height), free.max);
        // Its own ground, so a press between its rows is not the page's.
        ui.interact(rect, ui.id().with("ground"), Sense::click());
        ui.painter().rect_filled(Rect::from_min_max(rect.min, pos2(rect.right(), screen.bottom())), CornerRadius { nw: 18, ne: 18, sw: 0, se: 0 }, PANEL);
        let title = ui.painter().layout_job(caps(heading, 12.0));
        ui.painter().galley(pos2(rect.left() + SIDE, rect.top() + 32.0 - title.size().y / 2.0), title, MUTED);
        let shut = icon(ui, Rect::from_center_size(pos2(rect.right() - 32.0, rect.top() + 32.0), vec2(48.0, 48.0)), "shut", 1.8, cross).clicked();
        let inner = Rect::from_min_max(pos2(rect.left() + SIDE, rect.top() + SHEET_HEAD_H), pos2(rect.right() - SIDE, rect.bottom() - 12.0));
        let ui = &mut ui.new_child(UiBuilder::new().max_rect(inner));
        ui.set_clip_rect(inner.expand2(vec2(SIDE, 0.0)));
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        add(ui);
        page.clicked() || shut
    }).inner
}

/// All that is said of `v` and of its band, in a sheet no higher than
/// `most`; whether it was put away.
fn about(ctx: &egui::Context, free: Rect, v: &Variation, take: &Take, width: f32, most: f32) -> bool {
    let said = [(title(TRACKS[v.piece].name), &*take.score.summary), (v.band.name.to_string(), v.band.about)];
    let said: Vec<_> = ctx.fonts(|f| {
        let text = |text: &str, size: f32, ink: Color32| {
            let mut job = LayoutJob::default();
            job.append(text, 0.0, egui::TextFormat { font_id: mono(size), color: ink, line_height: Some(size + 8.0), ..Default::default() });
            job.wrap.max_width = width;
            f.layout_job(job)
        };
        said.iter().map(|(name, about)| (text(name, 16.0, PARCHMENT), text(about, 14.0, MUTED))).collect()
    });
    let whole = said.iter().map(|(n, a)| n.size().y + a.size().y + 24.0).sum::<f32>() + SHEET_HEAD_H + 12.0;
    risen(ctx, free, "ABOUT THIS PLAY", whole.min(most), |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (name, about) in said {
                let (rect, _) = ui.allocate_exact_size(vec2(width, name.size().y + about.size().y + 24.0), Sense::hover());
                let under = rect.min + vec2(0.0, name.size().y + 4.0);
                ui.painter().galley(rect.min, name, PARCHMENT);
                ui.painter().galley(under, about, MUTED);
            }
        });
    })
}

/// `entries` in a sheet no higher than `most`, scrolling where they are
/// more; the one pressed, and whether the sheet is to go, as it is once one
/// is.
fn list(ctx: &egui::Context, free: Rect, heading: &str, entries: Vec<Entry>, width: f32, most: f32) -> (Option<usize>, bool) {
    const PAD: f32 = 14.0;
    let rows: Vec<(Arc<Galley>, Option<Arc<Galley>>, bool)> = ctx.fonts(|f| {
        let wrap = width - 2.0 * PAD;
        entries.into_iter().map(|e| (f.layout(e.name, mono(16.0), PARCHMENT, wrap), (!e.about.is_empty()).then(|| f.layout(e.about, mono(13.0), MUTED, wrap)), e.on)).collect()
    });
    let height = |(name, about, _): &(Arc<Galley>, Option<Arc<Galley>>, bool)| 2.0 * PAD + name.size().y + about.as_ref().map_or(0.0, |a| 6.0 + a.size().y);
    let whole = rows.iter().map(|r| height(r) + 4.0).sum::<f32>() + SHEET_HEAD_H + 16.0;
    let mut picked = None;
    let away = risen(ctx, free, heading, whole.min(most), |ui| {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (i, row) in rows.iter().enumerate() {
                let (rect, press) = ui.allocate_exact_size(vec2(width, height(row)), Sense::click());
                let (name, about, on) = row;
                let p = ui.painter();
                if press.is_pointer_button_down_on() {
                    p.rect_filled(rect, 10.0, RULE);
                } else if *on {
                    p.rect_filled(rect, 10.0, MARK);
                }
                p.galley(rect.min + vec2(PAD, PAD), name.clone(), PARCHMENT);
                if let Some(about) = about {
                    p.galley(rect.min + vec2(PAD, PAD + name.size().y + 6.0), about.clone(), MUTED);
                }
                if press.clicked() {
                    picked = Some(i);
                }
                ui.add_space(4.0);
            }
        });
    });
    (picked, away || picked.is_some())
}

const KEY_H: f32 = 60.0;
const PAD_H: f32 = SHEET_HEAD_H + 56.0 + 4.0 * (KEY_H + 8.0) + 8.0 + 56.0 + 16.0;

/// The seed and the keys it is typed with, a die for a random one; whether
/// it is done with.
fn pad(ui: &mut egui::Ui, player: &mut Player, fresh: &mut bool) -> bool {
    let all = ui.max_rect();
    let p = ui.painter();
    let (text, ink) = if player.seed.is_empty() { ("none", MUTED) } else { (player.seed.as_str(), PARCHMENT) };
    let seed = p.layout_no_wrap(text.to_string(), mono(32.0), ink);
    let at = pos2(all.left() + 6.0, all.top());
    if *fresh && !player.seed.is_empty() {
        p.rect_filled(Rect::from_min_size(at, seed.size()).expand2(vec2(6.0, 0.0)), 4.0, LAMP_LOW);
    }
    p.galley(at, seed, ink);

    let w = (all.width() - 16.0) / 3.0;
    let key = |k: usize| Rect::from_min_size(pos2(all.left() + (k % 3) as f32 * (w + 8.0), all.top() + 56.0 + (k / 3) as f32 * (KEY_H + 8.0)), vec2(w, KEY_H));
    let mut press = |rect: Rect, id: usize| {
        let press = hit(ui, rect, ("key", id));
        ui.painter().rect_filled(rect, 10.0, if press.is_pointer_button_down_on() { EDGE } else { RULE });
        press.clicked()
    };
    let digits = [1, 2, 3, 4, 5, 6, 7, 8, 9];
    let typed = digits.into_iter().find(|d| press(key(d - 1), *d));
    let (rolled, zero, back) = (press(key(9), 10), press(key(10), 0), press(key(11), 11));
    for d in digits {
        ui.painter().text(key(d - 1).center(), Align2::CENTER_CENTER, d.to_string(), mono(22.0), PARCHMENT);
    }
    ui.painter().text(key(10).center(), Align2::CENTER_CENTER, "0", mono(22.0), PARCHMENT);
    larger(ui, key(9).center(), 1.6, |ui| die(ui.painter(), key(9).center(), PARCHMENT));
    larger(ui, key(11).center(), 1.4, |ui| rub_out(ui.painter(), key(11).center(), PARCHMENT));

    if let Some(d) = typed.or(zero.then_some(0)) {
        if *fresh || player.seed == "0" {
            player.seed.clear();
        }
        player.seed.push_str(&d.to_string());
        player.seed.truncate(9);
        *fresh = false;
    }
    if back {
        player.seed.pop();
        *fresh = false;
    }
    if rolled {
        player.seed = player.rng.below(SEEDS as usize).to_string();
        *fresh = true;
    }
    wide(ui, Rect::from_min_size(pos2(all.left(), key(11).bottom() + 16.0), vec2(all.width(), 56.0)), "done", "Done", true, true).clicked()
}

fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY.into()))
}

/// Draws `draw` `k` times the size it draws itself, about `c`; what it
/// takes presses on stays where it is.
fn larger<R>(ui: &mut egui::Ui, c: Pos2, k: f32, draw: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let (ctx, layer) = (ui.ctx().clone(), ui.layer_id());
    let from = ctx.graphics(|g| g.get(layer).map_or(ShapeIdx(0), |l| l.next_idx()));
    let drawn = draw(ui);
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        let to = list.next_idx();
        list.transform_range(from, to, TSTransform::new(c.to_vec2() * (1.0 - k), k));
    });
    drawn
}

/// A round button of the transport: the lit one is on, or the main action.
fn round(ui: &mut egui::Ui, rect: Rect, id: &str, glyph: Glyph, lit: bool, k: f32) -> Response {
    let press = hit(ui, rect, id);
    let (c, r, down) = (rect.center(), rect.width() / 2.0, press.is_pointer_button_down_on());
    let p = ui.painter();
    if lit {
        p.circle_filled(c, r, if down { LAMP_HOVER } else { LAMP });
    } else {
        p.circle_filled(c, r, if down { RULE } else { PANEL });
        p.circle_stroke(c, r - 0.5, Stroke::new(1.0_f32, EDGE));
    }
    larger(ui, c, k, |ui| paint_glyph(ui.painter(), c, glyph, if lit { INK } else { PARCHMENT }));
    press
}

/// A sign with nothing behind it until pressed.
fn icon(ui: &mut egui::Ui, rect: Rect, id: impl std::hash::Hash, k: f32, paint: impl Fn(&egui::Painter, Pos2, Color32)) -> Response {
    let press = hit(ui, rect, id);
    if press.is_pointer_button_down_on() {
        ui.painter().circle_filled(rect.center(), rect.width() / 2.0, RULE);
    }
    larger(ui, rect.center(), k, |ui| paint(ui.painter(), rect.center(), MUTED));
    press
}

/// A small button with rounded ends.
fn pill(ui: &mut egui::Ui, rect: Rect, id: &str, text: &str) -> Response {
    let press = hit(ui, rect, id);
    let p = ui.painter();
    let shape = rect.shrink2(vec2(0.0, 3.0));
    p.rect_filled(shape, 19.0, if press.is_pointer_button_down_on() { RULE } else { PANEL });
    p.rect_stroke(shape, 19.0, Stroke::new(1.0_f32, EDGE), StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, text, mono(13.0), PARCHMENT);
    press
}

/// A wide button, `lit` where it is the page's main action, dimmed where it
/// is not yet to be pressed.
fn wide(ui: &mut egui::Ui, rect: Rect, id: &str, text: &str, lit: bool, ready: bool) -> Response {
    let press = hit(ui, rect, id);
    let down = ready && press.is_pointer_button_down_on();
    let p = ui.painter();
    if lit {
        p.rect_filled(rect, 14.0, if !ready { LAMP_LOW } else if down { LAMP_HOVER } else { LAMP });
    } else {
        p.rect_filled(rect, 14.0, if down { RULE } else { Color32::TRANSPARENT });
        p.rect_stroke(rect, 14.0, Stroke::new(1.0_f32, if ready { LAMP } else { LAMP_LOW }), StrokeKind::Inside);
    }
    p.text(rect.center(), Align2::CENTER_CENTER, text, mono(15.0), if lit { INK } else if ready { PARCHMENT } else { MUTED });
    press
}

fn page_sign(p: &egui::Painter, c: Pos2, page: Page, ink: Color32) {
    let line = Stroke::new(2.0_f32, ink);
    match page {
        // A sound's bars.
        Page::Playing => {
            for (x, h) in [(-7.0, 3.0), (-2.5, 7.5), (2.0, 4.5), (6.5, 6.0)] {
                p.line_segment([c + vec2(x, -h), c + vec2(x, h)], line);
            }
        }
        Page::Queue => {
            for (y, w) in [(-5.5, 8.0), (0.0, 8.0), (5.5, 2.0)] {
                p.line_segment([c + vec2(-8.0, y), c + vec2(w, y)], line);
            }
        }
        // Sliders, each set somewhere of its own.
        Page::Choose => {
            for (y, x) in [(-5.5, 3.0), (0.0, -3.5), (5.5, 1.0)] {
                p.line_segment([c + vec2(-8.0, y), c + vec2(8.0, y)], line);
                p.circle_filled(c + vec2(x, y), 3.0, ink);
            }
        }
    }
}

/// An arrowhead to the right: there is a page behind this.
fn onward(p: &egui::Painter, c: Pos2) {
    p.add(Shape::line(vec![c + vec2(-2.5, -5.0), c + vec2(2.5, 0.0), c + vec2(-2.5, 5.0)], Stroke::new(1.8_f32, MUTED)));
}

/// An arrow down into a tray: to be fetched and kept here.
fn down_into(p: &egui::Painter, c: Pos2, ink: Color32) {
    let line = Stroke::new(1.8_f32, ink);
    p.line_segment([c + vec2(0.0, -7.0), c + vec2(0.0, 2.0)], line);
    p.add(Shape::line(vec![c + vec2(-4.0, -1.5), c + vec2(0.0, 2.5), c + vec2(4.0, -1.5)], line));
    p.add(Shape::line(vec![c + vec2(-7.0, 3.0), c + vec2(-7.0, 7.0), c + vec2(7.0, 7.0), c + vec2(7.0, 3.0)], line));
}

/// The key that takes the last digit away.
fn rub_out(p: &egui::Painter, c: Pos2, ink: Color32) {
    let tag = [vec2(-9.0, 0.0), vec2(-4.0, -6.0), vec2(9.0, -6.0), vec2(9.0, 6.0), vec2(-4.0, 6.0)];
    p.add(Shape::closed_line(tag.iter().map(|d| c + *d).collect(), Stroke::new(1.4_f32, ink)));
    cross(p, c + vec2(2.0, 0.0), ink);
}
