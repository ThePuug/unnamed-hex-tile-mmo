//! A page as panels: its summary shows every panel's most telling rows,
//! and a panel opens onto everything the source publishes of it. One panel
//! is open at a time, through the strip of tabs over the page or a
//! panel's own button, and closes back onto the summary.
//!
//! A panel is laid by hand, row by row, and names each number it lays by
//! its declaration (`common::metrics::Metric`), never by a field's name:
//! the publisher records through the same declaration. What every page's
//! panels share is here too: the rows of a gauge and of a timer, the
//! timers as a panel, and what the metrics themselves cost.

use eframe::egui;

use common::{
    glyphs::*,
    metrics::{self, Family, Kind, Metric},
    numfmt::{NumFmt, Overflow, Precision},
};

use crate::{feed::Feed, widgets::*};

/// Timing values, ms.
pub const TIME5: NumFmt = NumFmt { width: 5, precision: Precision::Collapsing, overflow: Overflow::Suffix };
/// Counts.
pub const COUNT5: NumFmt = NumFmt { width: 5, precision: Precision::Integer, overflow: Overflow::Suffix };
const OVERRUN: NumFmt = NumFmt { width: 1, precision: Precision::Integer, overflow: Overflow::Clamp };

pub const EXPAND: &str = "[+]";
pub const COLLAPSE: &str = "[-]";

/// How many of the heaviest a summary shows of a list its panel opens
/// onto whole.
pub const HEAVIEST: usize = 3;

/// A packet against the most a datagram carries: one over it is dropped
/// whole, and its topic goes dark.
const DATAGRAM: f32 = 65507.0;
const ALARM_PACKET: Alarm = Alarm { bands: &[(32768.0, COLOR_DIM), (DATAGRAM as f64, COLOR_WARN), (f64::INFINITY, COLOR_CRITICAL)] };

/// What a source's timers are judged against: the alarm a p95 is coloured
/// by, the ceiling its history is drawn under, and the time over which a
/// publication counts as an overrun.
pub struct Budget {
    pub alarm: &'static Alarm,
    pub scale: f32,
    pub overrun: f64,
}

/// What a panel draws from: one source's feed, every metric its kind of
/// process declares, the character's size, how many seconds lie between
/// its publications, and its timers' budget.
pub struct View<'a> {
    pub feed: &'a Feed,
    pub declared: &'static [&'static Metric],
    pub cw: f32,
    pub rh: f32,
    pub interval: f64,
    pub budget: &'static Budget,
}

pub type Draw = fn(&mut egui::Ui, &View);

/// One subject of a page: the column its summary stands in, the few rows
/// that say how it is doing, and everything published of it.
pub struct Panel {
    pub label: &'static str,
    pub column: usize,
    pub summary: Draw,
    pub detail: Draw,
}

/// The panel every process has: what its metrics cost.
pub const METRICS: Panel = Panel { label: "METRICS", column: 2, summary: metrics_summary, detail: metrics_detail };

/// The page: the tabs, then the summary of every panel or the one `open`.
pub fn draw(ui: &mut egui::Ui, panels: &[Panel], open: &mut Option<usize>, view: &View) {
    *open = open.filter(|&at| at < panels.len());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let tabs = std::iter::once((None, "SUMMARY")).chain(panels.iter().enumerate().map(|(at, panel)| (Some(at), panel.label)));
        for (tab, label) in tabs {
            let lit = tab == *open;
            let text = format!("{}{label}{} ", if lit { "[" } else { " " }, if lit { "]" } else { " " });
            if button(ui, &text, if lit { COLOR_NORMAL } else { COLOR_DIM }) {
                *open = tab;
            }
        }
    });
    ui.add_space(4.0);
    let shown = *open;
    match shown {
        None => ui.columns(3, |cols| {
            for (at, panel) in panels.iter().enumerate() {
                if draw_panel(&mut cols[panel.column], panel.label, EXPAND, |ui| (panel.summary)(ui, view)) {
                    *open = Some(at);
                }
            }
        }),
        Some(at) => {
            if button(ui, &format!("{COLLAPSE} {}", panels[at].label), COLOR_NORMAL) {
                *open = None;
            }
            ui.add_space(4.0);
            (panels[at].detail)(ui, view);
        }
    }
}

/// `rows` down three columns, in their order.
pub fn spread<T>(ui: &mut egui::Ui, rows: &[T], mut draw: impl FnMut(&mut egui::Ui, &T)) {
    let per = rows.len().div_ceil(3).max(1);
    ui.columns(3, |cols| {
        for (col, chunk) in cols.iter_mut().zip(rows.chunks(per)) {
            for row in chunk {
                draw(col, row);
            }
        }
    });
}

impl<'a> View<'a> {
    /// The metric's newest value, 0 where none has arrived.
    pub fn latest(&self, metric: &Metric) -> f64 {
        self.feed.latest(&metric.key())
    }

    /// The metric's values, oldest first.
    pub fn history(&self, metric: &Metric) -> Vec<f32> {
        self.feed.history(&metric.key())
    }

    /// The most, and the sum, of what the metric's history shows.
    pub fn peak(&self, metric: &Metric) -> f64 {
        self.feed.peak(&metric.key(), self.bars())
    }

    pub fn sum(&self, metric: &Metric) -> f64 {
        self.feed.sum(&metric.key(), self.bars())
    }

    /// A family's labels, in the order the source first published them.
    pub fn labels(&self, family: &Family) -> Vec<&'a str> {
        let prefix = family.prefix();
        self.feed.under(&prefix).map(|(_, label)| label).collect()
    }

    /// The newest value of a family's `label`.
    pub fn latest_in(&self, family: &Family, label: &str) -> f64 {
        self.feed.latest(&family.key(label))
    }

    pub fn bars(&self) -> usize {
        bar_count(self.cw)
    }

    pub fn row(&self, ui: &mut egui::Ui, f: impl FnOnce(&mut Seg)) {
        seg_row(ui, self.cw, self.rh, f);
    }

    /// A value published once a publication, as its rate a second.
    pub fn a_second(&self, value: f64) -> f64 {
        if self.interval > 0.0 { value / self.interval } else { 0.0 }
    }

    /// A metric's row: its label, its newest value, its history under
    /// `scale` coloured by `alarm`, and the most the history shows.
    #[allow(clippy::too_many_arguments)]
    pub fn gauge(&self, ui: &mut egui::Ui, label: &str, metric: &Metric, fmt: &NumFmt, unit: &str, scale: SparkScale, alarm: &Alarm) {
        self.gauge_of(ui, label, &self.history(metric), fmt, unit, scale, alarm);
    }

    /// A gauge's row of a history worked out here, oldest first.
    #[allow(clippy::too_many_arguments)]
    pub fn gauge_of(&self, ui: &mut egui::Ui, label: &str, history: &[f32], fmt: &NumFmt, unit: &str, scale: SparkScale, alarm: &Alarm) {
        let shown = &history[history.len().saturating_sub(self.bars())..];
        let latest = shown.last().copied().unwrap_or(0.0) as f64;
        let peak = shown.iter().copied().fold(0.0_f32, f32::max) as f64;
        self.row(ui, |s| {
            s.half(&fit_half(label), COLOR_DIM);
            s.half(&format!("{:>5}{:<2}", fmt.fmt(latest), unit), COLOR_DIM);
            s.spark(history, scale, alarm);
            s.half(&format!("{:<2}{:<5}", GLYPH_PEAK, fmt.fmt(peak)), COLOR_DIM);
        });
    }

    /// Every timer the source's kind declares that it has published, the
    /// recorder's own among them.
    pub fn timers(&self) -> Vec<&'static Metric> {
        self.declared.iter().chain(metrics::OWN).copied().filter(|metric| metric.kind == Kind::Timer && !self.history(metric).is_empty()).collect()
    }

    /// A timer's row under its name: its p95 over the last publication,
    /// that over time against the budget, its peak, how many
    /// publications overran, and how many times it ran.
    pub fn timing(&self, ui: &mut egui::Ui, timer: &Metric) {
        self.timing_as(ui, timer.name, timer);
    }

    /// A timer's row under another name.
    pub fn timing_as(&self, ui: &mut egui::Ui, shown: &str, timer: &Metric) {
        let bars = self.bars();
        let shown: String = if shown.chars().count() > 15 { shown.chars().take(15).collect() } else { format!("{shown:>15}") };
        self.row(ui, |s| {
            s.full(&shown, COLOR_DIM);
            s.half(&format!("{:>5}{:<2}", TIME5.fmt(self.latest(timer)), "ms"), COLOR_DIM);
            s.spark(&self.history(timer), SparkScale::Fixed(self.budget.scale), self.budget.alarm);
            s.half(&format!("{:<2}{:<5}", GLYPH_PEAK, TIME5.fmt(self.peak(timer))), COLOR_DIM);
            let over = self.feed.over(&timer.key(), bars, self.budget.overrun) as f64;
            s.quarter(&format!("{}{:<2}", OVERRUN.fmt(over), GLYPH_OVERRUN), ANY.color(over));
            s.half(&format!("n={:<5}", COUNT5.fmt(self.feed.sum(&timer.runs_key(), bars))), COLOR_DIM);
        });
    }

    /// The timers declared as the metrics' own overhead.
    fn overhead(&self) -> Vec<&'static Metric> {
        self.timers().into_iter().filter(|timer| timer.overhead).collect()
    }

    /// What the metrics cost the process, in milliseconds a second,
    /// oldest first: each overhead timer's p95 times how often it ran.
    /// Among them the recorder times what keeping every value took, on
    /// whichever thread recorded it. Two costs are in no timer and can
    /// only be seen against a build without the metrics: the engine
    /// timing each GPU pass, and a debug client counting every
    /// allocation.
    pub fn cost(&self) -> Vec<f32> {
        let mut total: Vec<f32> = Vec::new();
        for timer in self.overhead() {
            let (each, runs) = (self.history(timer), self.feed.history(&timer.runs_key()));
            let n = each.len().min(runs.len());
            if total.len() < n {
                let short = n - total.len();
                total.splice(0..0, std::iter::repeat_n(0.0, short));
            }
            let at = total.len() - n;
            for i in 0..n {
                total[at + i] += each[each.len() - n + i] * runs[runs.len() - n + i];
            }
        }
        total.iter().map(|&ms| self.a_second(ms as f64) as f32).collect()
    }
}

/// The heaviest timers now.
pub fn timings_summary(ui: &mut egui::Ui, v: &View) {
    let mut timers = v.timers();
    timers.sort_by(|a, b| v.latest(b).total_cmp(&v.latest(a)));
    if timers.is_empty() {
        v.row(ui, |s| s.half("     --", COLOR_DIM));
    }
    for timer in timers.into_iter().take(HEAVIEST) {
        v.timing(ui, timer);
    }
}

/// Every timer, by name.
pub fn timings_detail(ui: &mut egui::Ui, v: &View) {
    let mut timers = v.timers();
    timers.sort_by_key(|timer| timer.name);
    spread(ui, &timers, |ui, timer| v.timing(ui, timer));
}

/// What the metrics cost: the process's time, and the bytes sent, each a
/// second.
fn metrics_summary(ui: &mut egui::Ui, v: &View) {
    v.gauge_of(ui, " COST/s", &v.cost(), &TIME5, "ms", SparkScale::Auto, &DIM);
    let sent: Vec<f32> = v.history(&metrics::BYTES).iter().map(|&bytes| v.a_second(bytes as f64) as f32).collect();
    v.gauge_of(ui, " SENT/s", &sent, &COUNT5, "B", SparkScale::Auto, &DIM);
}

/// The cost a timer at a time and the values recorded a second; and a
/// publication on the wire: its packets and fields, its largest packet
/// against a datagram's limit, and each topic's bytes, fattest first.
fn metrics_detail(ui: &mut egui::Ui, v: &View) {
    ui.columns(3, |cols| {
        draw_section(&mut cols[0], "COST", |ui| {
            metrics_summary(ui, v);
            for timer in v.overhead() {
                v.timing(ui, timer);
            }
            v.row(ui, |s| {
                s.half("RECRD/s", COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(v.a_second(v.latest(&metrics::RECORDED)))), COLOR_DIM);
                s.half(" timers", COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(v.timers().len() as f64)), COLOR_DIM);
            });
        });
        draw_section(&mut cols[1], "PUBLICATION", |ui| {
            let largest = v.latest(&metrics::LARGEST);
            v.row(ui, |s| {
                s.half("PACKETS", COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(v.latest(&metrics::PACKETS))), COLOR_DIM);
                s.half(" fields", COLOR_DIM);
                s.half(&format!("{:>5}  ", COUNT5.fmt(v.latest(&metrics::FIELDS))), COLOR_DIM);
                s.half("largest", COLOR_DIM);
                s.half(&format!("{:>5}{:<2}", COUNT5.fmt(largest), "B"), ALARM_PACKET.color(largest));
            });
            let mut topics = v.labels(&metrics::TOPIC_BYTES);
            topics.sort_by(|a, b| v.latest_in(&metrics::TOPIC_BYTES, b).total_cmp(&v.latest_in(&metrics::TOPIC_BYTES, a)));
            for topic in topics {
                let history = v.feed.history(&metrics::TOPIC_BYTES.key(topic));
                v.gauge_of(ui, topic, &history, &COUNT5, "B", SparkScale::Fixed(DATAGRAM), &ALARM_PACKET);
            }
        });
    });
}
