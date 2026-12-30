use std::collections::VecDeque;
use std::net::{Ipv4Addr, UdpSocket};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use bevy::prelude::*;
use ::renet::{ConnectionConfig, RenetClient};
use renet_netcode::{ClientAuthentication, ConnectToken, NetcodeClientTransport};

use common::network::*;
use common_bevy::message::{Do, Event};
use login::service::Refusal;

use crate::plugins::shell::Entered;

/// The first retry waits this long, each after it twice the one before, up
/// to `BACKOFF_CAP`.
const BACKOFF_FIRST: Duration = Duration::from_secs(1);
const BACKOFF_CAP: Duration = Duration::from_secs(30);
/// How many failures in a row the client tries again after by itself, ten
/// minutes of them. Every try asks the login service, which is paid for by
/// the ask, so a client left open by a world that is down stops asking.
const TRIES: u32 = 24;

// ── Added latency ──

/// Latency the client adds to its own traffic, as a round trip, for
/// playing as a far player would (the dev console's Latency menu): each
/// message waits half of it each way, a tenth more or less at random, and
/// never overtakes one sent before it on its channel. Zero adds none.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct AddedLatency(pub Duration);

impl AddedLatency {
    /// The most that may be added
    pub const MOST: Duration = Duration::from_millis(250);

    /// How long one message waits on its way
    fn one_way(self) -> Duration {
        (self.0 / 2).mul_f64(rand::random_range(0.9..1.1))
    }
}

/// Messages held back by [`AddedLatency`] until their time, in the order
/// they came: one queue a direction a channel.
struct Held<T>(VecDeque<(Duration, T)>);

impl<T> Default for Held<T> {
    fn default() -> Self {
        Self(VecDeque::new())
    }
}

impl<T> Held<T> {
    /// Holds `item`, come at `now`, for `wait`, and never past one held
    /// before it
    fn push(&mut self, now: Duration, wait: Duration, item: T) {
        let after = self.0.back().map_or(Duration::ZERO, |&(at, _)| at);
        self.0.push_back(((now + wait).max(after), item));
    }

    /// The first item held, once its time has come by `now`
    fn pop(&mut self, now: Duration) -> Option<T> {
        if self.0.front()?.0 > now {
            return None;
        }
        self.0.pop_front().map(|(_, item)| item)
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A channel's place among the held queues
fn lane(channel: u8) -> usize {
    channel as usize % CHANNELS
}

const CHANNELS: usize = 3;

// ── Wrapper resource ──

/// Owns the renet client and transport. Game systems access this, never renet
/// directly. It exists only while a connection is being made or held: a failed
/// or dropped connection removes it, and `Link` says when the next one is made.
#[derive(Resource)]
pub struct ClientNet {
    client: RenetClient,
    transport: NetcodeClientTransport,
    send_timer: f32,
    added: AddedLatency,
    opened: Instant,
    /// What the client sent, held by `added`, with its channel
    sending: Held<(u8, Vec<u8>)>,
    /// What came from the server, held by `added`, a queue a channel
    arriving: [Held<::renet::Bytes>; CHANNELS],
    /// The worlds left whose last message is still to come, by channel
    leaving: [u32; CHANNELS],
}

/// Tells the server the client is leaving. Without it the server learns
/// of a closed window only from netcode's 15 s timeout, and the player
/// stands there for a client that reconnects in the meantime, at the
/// very tile it spawns on.
impl Drop for ClientNet {
    fn drop(&mut self) {
        self.transport.disconnect();
    }
}

/// What a file of this client's player is called in its data folder: `stem`,
/// or `stem-<name>` where `IDENTITY` names another, so a second client on
/// one machine is a second player.
pub fn named(stem: &str) -> String {
    std::env::var("IDENTITY").map_or(stem.to_owned(), |name| format!("{stem}-{name}"))
}

/// Who this client is to the server: the key it made on its first run and
/// keeps in its data folder, in `identity` ([`named`]). A key that cannot
/// be kept lasts the run.
fn identity() -> Identity {
    let path = user_data::folder("client").map(|folder| folder.join(named("identity")));
    let kept = path.as_ref().and_then(|path| std::fs::read(path).ok()).and_then(|bytes| <[u8; 16]>::try_from(bytes).ok());
    Identity::Key(kept.unwrap_or_else(|| {
        let key: [u8; 16] = rand::random();
        let written = path.as_ref().ok_or_else(|| "no data folder".to_owned()).and_then(|path| {
            std::fs::create_dir_all(path.parent().expect("a file in a folder")).and_then(|_| std::fs::write(path, key)).map_err(|e| e.to_string())
        });
        if let Err(e) = written {
            warn!("identity: the key could not be kept, and names a new player next run: {e}");
        }
        key
    }))
}

/// Why there is no way in, and whether there may be one later: a client
/// out of date stays so for as long as it runs.
struct NoWay {
    reason: String,
    later: bool,
}

impl From<String> for NoWay {
    fn from(reason: String) -> Self {
        Self { reason, later: true }
    }
}

/// What a client connects with: the token that lets it in and says where
/// the server is, and the socket the server's router was opened to.
struct Way {
    token: ConnectToken,
    socket: UdpSocket,
}

/// How the client finds the server. Only a client built with `admin` can
/// be told, and it waits to be: every other goes through the login
/// service.
#[derive(Resource, Clone, Copy, Debug, Eq, PartialEq)]
pub enum Route {
    #[cfg(feature = "admin")]
    Unchosen,
    /// To the server on this machine, asking no one.
    #[cfg(feature = "admin")]
    Local,
    Login,
}

impl Default for Route {
    fn default() -> Self {
        #[cfg(feature = "admin")]
        return Route::Unchosen;
        #[cfg(not(feature = "admin"))]
        return Route::Login;
    }
}

impl Route {
    /// Whether the client has been told how to connect.
    pub fn is_chosen(self) -> bool {
        self != Route::default() || !cfg!(feature = "admin")
    }
}

/// Finds the way in by `route`, which blocks for as long as the login
/// service takes.
fn find_way(route: Route) -> Result<Way, NoWay> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| e.to_string())?;
    match route {
        #[cfg(feature = "admin")]
        Route::Unchosen => Err("Not told how to connect".to_owned().into()),
        #[cfg(feature = "admin")]
        Route::Local => Ok(Way { token: own_token()?, socket }),
        Route::Login => ask_way(socket),
    }
}

/// The way in by the login service, which has the server's router opened
/// to `socket`.
fn ask_way(socket: UdpSocket) -> Result<Way, NoWay> {
    let identity = identity();
    let token = login::service::join(&socket, identity.provider(), identity.name(), PROTOCOL_ID)
        .map_err(|refused| NoWay { later: refused != Refusal::OutOfDate, reason: refused.to_string() })?;
    Ok(Way { token: ConnectToken::read(&mut token.as_slice()).map_err(|e| e.to_string())?, socket })
}

/// A token for the server last opened on this machine, or the one on
/// `PORT` where that is set, sealed with the key it keeps here.
#[cfg(feature = "admin")]
fn own_token() -> Result<ConnectToken, String> {
    const SECONDS: u64 = 60;
    const TIMEOUT_SECONDS: i32 = 15;
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).expect("the clock is past 1970");
    let port = std::env::var_os("PORT").map(|_| common::network::port());
    let (port, key) = login::kept::last_opened(port).ok_or("No server has been opened on this machine")?;
    let server = (Ipv4Addr::LOCALHOST, port).into();
    ConnectToken::generate(now, PROTOCOL_ID, SECONDS, rand::random(), TIMEOUT_SECONDS, vec![server], Some(&identity().user_data()), &key).map_err(|e| e.to_string())
}

impl ClientNet {
    fn new(Way { token, socket }: Way) -> Result<Self, String> {
        let current_time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).expect("the clock is past 1970");
        let transport = NetcodeClientTransport::new(current_time, ClientAuthentication::Secure { connect_token: token }, socket).map_err(|e| e.to_string())?;

        let mut config = ConnectionConfig::default();
        config.server_channels_config[Channel::Ordered as usize].max_memory_usage_bytes = ORDERED_MAX_MEMORY;
        config.server_channels_config[Channel::Stream as usize].max_memory_usage_bytes = STREAM_MAX_MEMORY;
        config.server_channels_config[Channel::Stream as usize].send_type = config.server_channels_config[Channel::Ordered as usize].send_type.clone();
        let client = RenetClient::new(config);

        Ok(Self {
            client,
            transport,
            send_timer: 0.0,
            added: AddedLatency::default(),
            opened: Instant::now(),
            sending: Held::default(),
            arriving: Default::default(),
            leaving: Default::default(),
        })
    }

    // ── Send ──

    /// Queue a reliable message to the server.
    pub fn send_reliable(&mut self, channel: Channel, message: Vec<u8>) {
        self.send(channel.into(), message);
    }

    fn send(&mut self, channel: u8, message: Vec<u8>) {
        if self.added.0.is_zero() && self.sending.is_empty() {
            self.client.send_message(channel, message);
        } else {
            self.sending.push(self.opened.elapsed(), self.added.one_way(), (channel, message));
        }
    }

    /// Hands renet what the added latency has held long enough
    fn release_sends(&mut self) {
        let now = self.opened.elapsed();
        while let Some((channel, message)) = self.sending.pop(now) {
            self.client.send_message(channel, message);
        }
    }

    // ── Leaving ──

    /// Counts a world the client asks to leave. The server answers on each
    /// reliable channel after the last it sent of that world
    /// (`Event::Leave`), and until it has, what comes there is of it.
    pub fn leave(&mut self) {
        for channel in [Channel::Ordered, Channel::Stream] {
            self.leaving[channel as usize] += 1;
        }
    }

    /// Whether `message`, just come on `channel`, is of the world the
    /// client has asked to be in; hears the end of one it left.
    pub fn of_this_world(&mut self, channel: Channel, message: &Do, entered: &Entered) -> bool {
        let leaving = &mut self.leaving[channel as usize];
        if let Do { event: Event::Leave } = message {
            *leaving = leaving.saturating_sub(1);
            return false;
        }
        self.in_world(channel, entered)
    }

    /// Whether what comes on `channel` now is of the world the client has
    /// asked to be in.
    pub fn in_world(&self, channel: Channel, entered: &Entered) -> bool {
        entered.0 && self.leaving[channel as usize] == 0
    }

    // ── Receive ──

    pub fn receive_message(&mut self, channel: Channel) -> Option<::renet::Bytes> {
        let channel = u8::from(channel);
        let held = &mut self.arriving[lane(channel)];
        if held.is_empty() {
            self.client.receive_message(channel)
        } else {
            held.pop(self.opened.elapsed())
        }
    }

    /// Holds what has come from the server for the added latency
    fn hold_arrivals(&mut self) {
        if self.added.0.is_zero() {
            return;
        }
        let now = self.opened.elapsed();
        for channel in [Channel::Ordered, Channel::Stream].map(u8::from) {
            while let Some(message) = self.client.receive_message(channel) {
                self.arriving[lane(channel)].push(now, self.added.one_way(), message);
            }
        }
    }

    // ── Connection state ──

    pub fn is_connected(&self) -> bool {
        self.client.is_connected()
    }

    /// The round trip to the server as renet measures it, and the
    /// latency the client adds to its own traffic.
    pub fn rtt(&self) -> Duration {
        Duration::from_secs_f64(self.client.rtt()) + self.added.0
    }
}

/// Where the client stands with the server.
#[derive(Resource, Clone, Debug, PartialEq)]
pub enum Link {
    /// An attempt is under way; `failures` came before it.
    Connecting { failures: u32 },
    /// Waiting out the back-off after `failures` in a row, until `retry_at`
    /// on the real clock, or until the player asks where that is none.
    /// `reason` is why the last one failed.
    Waiting { failures: u32, retry_at: Option<Duration>, reason: String },
    Connected,
}

impl Default for Link {
    /// The first attempt is due at once.
    fn default() -> Self {
        Link::Waiting { failures: 0, retry_at: Some(Duration::ZERO), reason: String::new() }
    }
}

impl Link {
    pub fn is_connected(&self) -> bool {
        matches!(self, Link::Connected)
    }

    /// The link after an attempt or a connection failed for `reason` at
    /// `now`: a dropped connection counts as the first failure, so the
    /// client tries again after the shortest wait.
    fn failed(&self, reason: String, now: Duration) -> Link {
        let failures = match self {
            Link::Connecting { failures } | Link::Waiting { failures, .. } => failures + 1,
            Link::Connected => 1,
        };
        Link::Waiting { failures, retry_at: backoff(failures).map(|wait| now + wait), reason }
    }
}

/// The wait after `failures` failed attempts in a row, or none where they
/// are enough to stop at.
fn backoff(failures: u32) -> Option<Duration> {
    let doublings = failures.saturating_sub(1).min(16);
    (failures < TRIES).then(|| (BACKOFF_FIRST * 2u32.pow(doublings)).min(BACKOFF_CAP))
}

// ── Plugin ──

pub struct NetworkPlugin;

impl Plugin for NetworkPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Link>();
        app.init_resource::<Route>();
        app.init_resource::<AddedLatency>();
        app.init_resource::<Finding>();
        app.add_systems(PreUpdate, (find, connect, net_receive).chain());
        app.add_systems(PostUpdate, net_send);
    }
}

/// The way in as it is looked for, on a thread of its own: asking the
/// login service takes seconds.
#[derive(Resource, Default)]
struct Finding(Option<JoinHandle<Result<Way, NoWay>>>);

/// Looks for the way in when the back-off is out, and at once where a
/// route is chosen, whatever was under way by another.
fn find(mut commands: Commands, route: Res<Route>, mut finding: ResMut<Finding>, mut link: ResMut<Link>, time: Res<Time<Real>>) {
    if !route.is_chosen() {
        return;
    }
    if route.is_changed() {
        finding.0 = None;
        commands.remove_resource::<ClientNet>();
        *link = Link::default();
    }
    let Link::Waiting { failures, retry_at: Some(retry_at), .. } = *link else { return };
    if time.elapsed() < retry_at {
        return;
    }
    let route = *route;
    finding.0 = Some(std::thread::spawn(move || find_way(route)));
    *link = Link::Connecting { failures };
}

/// Opens a connection by the way in once it is found.
fn connect(mut commands: Commands, mut finding: ResMut<Finding>, mut link: ResMut<Link>, time: Res<Time<Real>>) {
    let Some(found) = finding.0.take_if(|finding| finding.is_finished()) else { return };
    let net = found.join().unwrap_or_else(|_| Err("Looking for the server failed".to_owned().into())).and_then(|way| Ok(ClientNet::new(way)?));
    match net {
        Ok(net) => commands.insert_resource(net),
        Err(NoWay { reason, later }) => {
            info!("No way in to the server: {reason}");
            *link = link.failed(reason, time.elapsed());
            if let (Link::Waiting { retry_at, .. }, false) = (&mut *link, later) {
                *retry_at = None;
            }
        }
    }
}

/// Process incoming packets, and notice a connection made or lost. An
/// unreachable server is an error from the socket, not a panic.
fn net_receive(
    mut commands: Commands,
    net: Option<ResMut<ClientNet>>,
    mut link: ResMut<Link>,
    added: Res<AddedLatency>,
    time: Res<Time>,
    real: Res<Time<Real>>,
) {
    let Some(mut net) = net else { return };
    net.added = *added;
    let ClientNet { ref mut client, ref mut transport, .. } = *net;
    let failure = match transport.update(time.delta(), client) {
        Err(e) => Some(e.to_string()),
        Ok(()) => {
            client.update(time.delta());
            client.disconnect_reason().map(|r| format!("{r:?}"))
        }
    };
    if let Some(reason) = failure {
        info!("Connection to server lost: {reason}");
        commands.remove_resource::<ClientNet>();
        *link = link.failed(reason, real.elapsed());
        return;
    } else if client.is_connected() && !link.is_connected() {
        info!("Connected to server");
        *link = Link::Connected;
    }
    net.hold_arrivals();
}

/// Rate-limited flush of outgoing packets.
fn net_send(net: Option<ResMut<ClientNet>>, time: Res<Time>) {
    let Some(mut net) = net else { return };
    net.release_sends();
    let send_interval = 1.0 / SEND_RATE;
    net.send_timer += time.delta_secs();
    if net.send_timer < send_interval {
        return;
    }
    net.send_timer -= send_interval;
    let ClientNet { ref mut client, ref mut transport, .. } = *net;
    // A failed send is noticed by the next receive, which drops the link.
    let _ = transport.send_packets(client);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_to_its_cap() {
        let waits: Vec<Duration> = (1..TRIES).map_while(backoff).collect();
        assert_eq!(waits.len(), TRIES as usize - 1);
        assert_eq!(waits[0], BACKOFF_FIRST);
        assert!(waits.windows(2).all(|w| w[1] >= w[0]), "never shrinks");
        assert!(waits.windows(2).take(3).all(|w| w[1] == w[0] * 2), "doubles at first");
        assert_eq!(*waits.last().unwrap(), BACKOFF_CAP);
    }

    #[test]
    fn enough_failures_in_a_row_wait_for_the_player_until_it_connects() {
        let mut link = Link::default();
        for _ in 0..TRIES {
            assert!(matches!(link, Link::Waiting { retry_at: Some(_), .. }), "{link:?}");
            link = link.failed("down".into(), Duration::ZERO);
        }
        assert!(matches!(link, Link::Waiting { retry_at: None, .. }), "{link:?}");
        assert!(matches!(Link::Connected.failed("lost".into(), Duration::ZERO), Link::Waiting { retry_at: Some(_), .. }));
    }

    #[test]
    fn a_dropped_connection_retries_after_the_shortest_wait() {
        let now = Duration::from_secs(100);
        let Link::Waiting { failures, retry_at, .. } = Link::Connected.failed("lost".into(), now) else { panic!() };
        assert_eq!(failures, 1);
        assert_eq!(retry_at, Some(now + BACKOFF_FIRST));
    }

    #[test]
    fn failures_in_a_row_accumulate() {
        let now = Duration::ZERO;
        let first = Link::Connecting { failures: 0 }.failed("a".into(), now);
        let Link::Waiting { failures, .. } = first else { panic!() };
        let second = Link::Connecting { failures }.failed("b".into(), now);
        let Link::Waiting { failures, retry_at, .. } = second else { panic!() };
        assert_eq!(failures, 2);
        assert_eq!(retry_at, Some(BACKOFF_FIRST * 2));
    }

    #[test]
    fn held_messages_wait_their_time_and_keep_their_order() {
        let ms = Duration::from_millis;
        let mut held = Held::default();
        held.push(ms(0), ms(100), 'a');
        held.push(ms(10), ms(50), 'b');
        assert_eq!(held.pop(ms(99)), None, "nothing before its time");
        assert_eq!(held.pop(ms(100)), Some('a'));
        assert_eq!(held.pop(ms(100)), Some('b'), "one sent after waits for the one before");
        assert_eq!(held.pop(ms(500)), None);
    }

    #[test]
    fn a_message_waits_half_the_round_trip_give_or_take_a_tenth() {
        let added = AddedLatency(Duration::from_millis(200));
        for _ in 0..100 {
            let wait = added.one_way().as_secs_f64();
            assert!((0.09..=0.11).contains(&wait), "{wait}");
        }
        assert!(AddedLatency::default().one_way().is_zero());
    }
}
