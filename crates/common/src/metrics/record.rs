//! The one way a metric is made: declared once as a [`Metric`] (or a
//! [`Family`] of them, told apart by a label only known as the program
//! runs), recorded through a [`Recorder`], and laid on a console panel by
//! the same declaration. A declaration says what producing the number
//! needs and no more: the topic it is published under, its name there, and
//! how the values recorded between two publications become the one
//! published. How it reads on a panel is the panel's.
//!
//! A process's metrics are declared in its module here (`client`,
//! `server`), so the process that records one and the console that lays
//! it name the same thing and a misspelling does not build. The recorder
//! declares its own (`metrics::OWN`): what recording and publishing cost.

use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::Instant,
};

use super::{Cadence, MetricsPacket, Publisher};

/// How the values recorded between two publications become the one
/// published.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The last recorded, kept until the next is. A family's is a label's
    /// for as long as it is recorded: one that was not since the last
    /// publication is in none after.
    Gauge,
    /// The most recorded since the last publication.
    Peak,
    /// The sum recorded since the last publication.
    Count,
    /// Milliseconds: the 95th percentile of what was recorded since the
    /// last publication, and how many were.
    Timer,
}

/// The topic every timer is published under.
pub const TIMINGS: &str = "timings";

#[derive(Debug)]
pub struct Metric {
    pub topic: &'static str,
    pub name: &'static str,
    pub kind: Kind,
    /// Whether this is time the metrics themselves take: a timer so
    /// marked is summed into what measuring costs.
    pub overhead: bool,
}

impl Metric {
    pub const fn gauge(topic: &'static str, name: &'static str) -> Self {
        Self { topic, name, kind: Kind::Gauge, overhead: false }
    }

    pub const fn peak(topic: &'static str, name: &'static str) -> Self {
        Self { topic, name, kind: Kind::Peak, overhead: false }
    }

    pub const fn count(topic: &'static str, name: &'static str) -> Self {
        Self { topic, name, kind: Kind::Count, overhead: false }
    }

    pub const fn timer(name: &'static str) -> Self {
        Self { topic: TIMINGS, name, kind: Kind::Timer, overhead: false }
    }

    pub const fn overhead(mut self) -> Self {
        self.overhead = true;
        self
    }

    /// One of these to each label recorded.
    pub const fn family(self) -> Family {
        Family(self)
    }

    /// The field a reader finds the value under, `topic/field`: a
    /// timer's is its p95.
    pub fn key(&self) -> String {
        match self.kind {
            Kind::Timer => format!("{}/{}.p95", self.topic, self.name),
            _ => format!("{}/{}", self.topic, self.name),
        }
    }

    /// The field holding how many times a timer ran.
    pub fn runs_key(&self) -> String {
        format!("{}/{}.n", self.topic, self.name)
    }
}

/// A metric to each label: a render pass, a level of detail, a layer of
/// the world.
#[derive(Debug)]
pub struct Family(Metric);

impl Family {
    /// The field `label`'s value is under.
    pub fn key(&self, label: &str) -> String {
        format!("{}{label}", self.prefix())
    }

    /// What every label's field starts with; the rest is the label.
    pub fn prefix(&self) -> String {
        format!("{}/{}/", self.0.topic, self.0.name)
    }
}

/// Declares each metric of a module and `ALL`, every one of them.
#[macro_export]
macro_rules! metrics {
    ($($(#[$doc:meta])* $name:ident = $made:expr;)*) => {
        $($(#[$doc])* pub static $name: $crate::metrics::Metric = $made;)*
        /// Every metric declared here.
        pub static ALL: &[&$crate::metrics::Metric] = &[$(&$name),*];
    };
}

const TOPIC: &str = "metrics";

metrics! {
    /// What keeping every sample took the threads that recorded them
    /// since the last publication, the wait for the lock and the clock's
    /// readings included.
    KEEPING = Metric::timer("keeping").overhead();
    /// What building and sending the last publication took.
    PUBLISHING = Metric::timer("publishing").overhead();
    /// Values recorded since the last publication.
    RECORDED = Metric::count(TOPIC, "recorded");
    /// The last publication on the wire: its bytes, packets and fields,
    /// and its largest packet, which a datagram's limit drops whole.
    BYTES = Metric::gauge(TOPIC, "bytes");
    PACKETS = Metric::gauge(TOPIC, "packets");
    FIELDS = Metric::gauge(TOPIC, "fields");
    LARGEST = Metric::gauge(TOPIC, "largest");
}

/// Each topic's bytes in the last publication.
pub static TOPIC_BYTES: Family = Metric::gauge(TOPIC, "topic").family();

/// How many clock reads price one, as a publication measures it.
const PRICED_READS: u32 = 64;

struct Entry {
    metric: &'static Metric,
    label: Option<String>,
    value: f32,
    samples: Vec<f32>,
    /// Whether it was recorded since the last publication.
    fresh: bool,
}

impl Entry {
    /// Whether it is a label's gauge that is measured no more.
    fn gone(&self) -> bool {
        !self.fresh && self.label.is_some() && self.metric.kind == Kind::Gauge
    }
}

#[derive(Default)]
struct State {
    /// Every metric recorded, in the order first recorded, which is the
    /// order its fields are published in: a reader recovers the order a
    /// producer reports a family's labels in.
    entries: Vec<Entry>,
    plain: HashMap<usize, usize>,
    labelled: HashMap<usize, HashMap<String, usize>>,
}

impl State {
    fn slot(&mut self, metric: &'static Metric, label: Option<&str>) -> usize {
        let id = std::ptr::from_ref(metric) as usize;
        let found = match label {
            None => self.plain.get(&id).copied(),
            Some(label) => self.labelled.get(&id).and_then(|labels| labels.get(label)).copied(),
        };
        found.unwrap_or_else(|| {
            let at = self.entries.len();
            self.entries.push(Entry { metric, label: label.map(str::to_owned), value: 0.0, samples: Vec::new(), fresh: false });
            match label {
                None => self.plain.insert(id, at),
                Some(label) => self.labelled.entry(id).or_default().insert(label.to_owned(), at),
            };
            at
        })
    }

    fn put(&mut self, metric: &'static Metric, label: Option<&str>, value: f32) {
        let at = self.slot(metric, label);
        let entry = &mut self.entries[at];
        entry.fresh = true;
        match metric.kind {
            Kind::Gauge => entry.value = value,
            Kind::Peak => entry.value = entry.value.max(value),
            Kind::Count => entry.value += value,
            Kind::Timer => entry.samples.push(value),
        }
    }

    /// Lets go of every label's gauge that is measured no more.
    fn let_go(&mut self) {
        if !self.entries.iter().any(Entry::gone) {
            return;
        }
        self.entries.retain(|entry| !entry.gone());
        (self.plain, self.labelled) = Default::default();
        for (at, entry) in self.entries.iter().enumerate() {
            let id = std::ptr::from_ref(entry.metric) as usize;
            match &entry.label {
                None => self.plain.insert(id, at),
                Some(label) => self.labelled.entry(id).or_default().insert(label.clone(), at),
            };
        }
    }
}

/// Everything a process records, and its publication. Shared: any thread
/// records through `&self`.
pub struct Recorder {
    publisher: Option<Publisher>,
    state: Mutex<State>,
    keeping_nanos: AtomicU64,
    clock_reads: AtomicU64,
    recorded: AtomicU64,
}

impl Recorder {
    /// A recorder publishing to `publisher`, or to no one: it records
    /// and empties all the same.
    pub fn new(publisher: Option<Publisher>) -> Self {
        Self { publisher, state: Mutex::default(), keeping_nanos: AtomicU64::new(0), clock_reads: AtomicU64::new(0), recorded: AtomicU64::new(0) }
    }

    pub fn record(&self, metric: &'static Metric, value: impl Into<f64>) {
        self.keep(metric, None, value.into() as f32, Instant::now(), 2);
    }

    /// Records `label`'s of a family.
    pub fn record_in(&self, family: &'static Family, label: &str, value: impl Into<f64>) {
        self.keep(&family.0, Some(label), value.into() as f32, Instant::now(), 2);
    }

    /// Times a timer until the guard drops.
    pub fn time(&self, timer: &'static Metric) -> Scope<'_> {
        debug_assert_eq!(timer.kind, Kind::Timer, "{} is no timer", timer.name);
        Scope { timer, start: Instant::now(), recorder: self }
    }

    /// Keeps a value, and what keeping it took since `from`, a clock
    /// read the caller made; `reads` is every read the value cost.
    fn keep(&self, metric: &'static Metric, label: Option<&str>, value: f32, from: Instant, reads: u64) {
        self.state.lock().unwrap().put(metric, label, value);
        self.keeping_nanos.fetch_add(from.elapsed().as_nanos() as u64, Ordering::Relaxed);
        self.clock_reads.fetch_add(reads, Ordering::Relaxed);
        self.recorded.fetch_add(1, Ordering::Relaxed);
    }

    /// Publishes every metric recorded, a packet a topic, stamped
    /// `timestamp_secs` of the publisher's clock; peaks, counts and
    /// timers start again.
    pub fn publish(&self, timestamp_secs: f64) {
        let started = Instant::now();
        for _ in 0..PRICED_READS {
            std::hint::black_box(Instant::now());
        }
        let a_read = started.elapsed().as_nanos() as f64 / PRICED_READS as f64;
        let keeping = self.keeping_nanos.swap(0, Ordering::Relaxed) as f64 + self.clock_reads.swap(0, Ordering::Relaxed) as f64 * a_read;

        let mut topics: Vec<(&'static str, Vec<(Cow<'static, str>, f32)>)> = Vec::new();
        {
            let mut state = self.state.lock().unwrap();
            state.put(&KEEPING, None, (keeping / 1e6) as f32);
            state.put(&RECORDED, None, self.recorded.swap(0, Ordering::Relaxed) as f32);
            state.let_go();
            for entry in &mut state.entries {
                entry.fresh = false;
                let metric = entry.metric;
                let fields = match topics.iter_mut().find(|(topic, _)| *topic == metric.topic) {
                    Some((_, fields)) => fields,
                    None => {
                        topics.push((metric.topic, Vec::new()));
                        &mut topics.last_mut().unwrap().1
                    }
                };
                let name: Cow<'static, str> = match &entry.label {
                    None => Cow::Borrowed(metric.name),
                    Some(label) => Cow::Owned(format!("{}/{label}", metric.name)),
                };
                match metric.kind {
                    Kind::Gauge => fields.push((name, entry.value)),
                    Kind::Peak | Kind::Count => fields.push((name, std::mem::take(&mut entry.value))),
                    Kind::Timer => {
                        entry.samples.sort_unstable_by(f32::total_cmp);
                        let p95 = crate::quantile(&entry.samples, 0.95).unwrap_or(0.0);
                        fields.push((Cow::Owned(format!("{name}.p95")), p95));
                        fields.push((Cow::Owned(format!("{name}.n")), entry.samples.len() as f32));
                        entry.samples.clear();
                    }
                }
            }
        }

        let Some(publisher) = &self.publisher else { return };
        let mut sent: Vec<(&'static str, u64)> = Vec::new();
        let mut carried = 0;
        for (topic, fields) in topics {
            carried += fields.len();
            let cadence = if topic == TIMINGS { Cadence::Event } else { Cadence::Snapshot };
            let before = publisher.sent();
            publisher.send(&MetricsPacket { group: Cow::Borrowed(topic), cadence, timestamp_secs, fields });
            sent.push((topic, publisher.sent() - before));
        }

        // This publication, in the next.
        let mut state = self.state.lock().unwrap();
        state.put(&BYTES, None, sent.iter().map(|&(_, bytes)| bytes).sum::<u64>() as f32);
        state.put(&PACKETS, None, sent.len() as f32);
        state.put(&FIELDS, None, carried as f32);
        state.put(&LARGEST, None, sent.iter().map(|&(_, bytes)| bytes).max().unwrap_or(0) as f32);
        for (topic, bytes) in sent {
            state.put(&TOPIC_BYTES.0, Some(topic), bytes as f32);
        }
        state.put(&PUBLISHING, None, started.elapsed().as_secs_f64() as f32 * 1000.0);
    }
}

/// Records the milliseconds it lived into its timer as it drops.
pub struct Scope<'a> {
    timer: &'static Metric,
    start: Instant,
    recorder: &'a Recorder,
}

impl Drop for Scope<'_> {
    fn drop(&mut self) {
        let end = Instant::now();
        let ms = (end - self.start).as_secs_f64() as f32 * 1000.0;
        self.recorder.keep(self.timer, None, ms, end, 3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::{client, publisher, server, subscriber};
    use std::net::{Ipv4Addr, SocketAddrV4};
    use std::time::Duration;

    static HELD: Metric = Metric::gauge("t", "held");
    static MOST: Metric = Metric::peak("t", "most");
    static SUMMED: Metric = Metric::count("t", "summed");
    static TIMED: Metric = Metric::timer("timed");
    static EACH: Family = Metric::count("t", "each").family();
    static NOW: Family = Metric::gauge("t", "now").family();

    /// A label's gauge is held while it is recorded and let go of once it is
    /// not, the rest keeping their places; one of no family is kept.
    #[test]
    fn a_labels_gauge_goes_as_it_is_measured_no_more() {
        let recorder = Recorder::new(None);
        let held = |recorder: &Recorder| recorder.state.lock().unwrap().entries.iter().filter(|entry| entry.metric.topic == "t").map(|entry| (entry.metric.name, entry.label.clone(), entry.value)).collect::<Vec<_>>();
        recorder.record_in(&NOW, "a", 1.0);
        recorder.record(&HELD, 2.0);
        recorder.record_in(&NOW, "b", 3.0);
        recorder.publish(1.0);
        recorder.record_in(&NOW, "b", 4.0);
        recorder.publish(2.0);
        assert_eq!(held(&recorder), [("held", None, 2.0), ("now", Some("b".into()), 4.0)]);
        recorder.record_in(&NOW, "a", 5.0);
        recorder.record_in(&NOW, "b", 6.0);
        recorder.publish(3.0);
        assert_eq!(held(&recorder), [("held", None, 2.0), ("now", Some("b".into()), 6.0), ("now", Some("a".into()), 5.0)]);
    }

    /// What a publication carries of each kind, and what the next
    /// carries with nothing recorded between: a gauge its last, a peak
    /// and a count nought, a timer no runs.
    #[test]
    fn each_kind_publishes_as_it_aggregates() {
        let group = SocketAddrV4::new(Ipv4Addr::new(239, 255, 51, 251), 5198);
        let reader = subscriber(group).expect("a reader");
        reader.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let recorder = Recorder::new(publisher(group).ok());
        for value in [3.0, 5.0, 4.0] {
            recorder.record(&HELD, value);
            recorder.record(&MOST, value);
            recorder.record(&SUMMED, value);
            recorder.record(&TIMED, value);
            recorder.record_in(&EACH, "a", value);
        }
        recorder.record_in(&EACH, "b", 1.0);

        let heard = |stamp: f64| {
            recorder.publish(stamp);
            let mut fields = HashMap::new();
            let mut buf = [0u8; 4096];
            while let Ok(n) = reader.recv(&mut buf) {
                let packet = MetricsPacket::decode(&buf[..n]).expect("it decodes");
                assert_eq!(packet.timestamp_secs, stamp);
                // The recorder's own topic is first recorded last.
                let last = packet.group == TOPIC;
                fields.extend(packet.fields.into_iter().map(|(name, value)| (format!("{}/{name}", packet.group), value)));
                if last {
                    break;
                }
            }
            fields
        };
        let first = heard(1.0);
        assert_eq!([first[&HELD.key()], first[&MOST.key()], first[&SUMMED.key()]], [4.0, 5.0, 12.0]);
        assert_eq!([first[&TIMED.key()], first[&TIMED.runs_key()]], [5.0, 3.0]);
        assert_eq!([first[&EACH.key("a")], first[&EACH.key("b")]], [12.0, 1.0]);
        let second = heard(2.0);
        assert_eq!([second[&HELD.key()], second[&MOST.key()], second[&SUMMED.key()]], [4.0, 0.0, 0.0]);
        assert_eq!(second[&TIMED.runs_key()], 0.0);
        assert!(second[&BYTES.key()] > 0.0, "the first publication's bytes are in the second");
    }

    /// No two metrics of a process are published under one field.
    #[test]
    fn every_metric_of_a_process_has_a_field_of_its_own() {
        for process in [client::ALL, server::ALL] {
            let mut keys: Vec<String> = process.iter().chain(ALL).map(|metric| metric.key()).collect();
            let all = keys.len();
            keys.sort();
            keys.dedup();
            assert_eq!(keys.len(), all);
        }
    }
}
