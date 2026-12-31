use std::collections::{HashMap, VecDeque};

use bevy::prelude::*;
use ::renet::{ClientId, ConnectionConfig, RenetServer, ServerEvent};
use login::{kept, service};

use common::network::*;
use common_bevy::message::Do;
use common_bevy::settings::{Setting, Settings};

use crate::transport::Transport;

// ── Connection events ──

/// Triggered when a client connects or disconnects.
#[derive(Event, Debug)]
pub enum NetServerEvent {
    ClientConnected { client_id: ClientId },
    ClientDisconnected { client_id: ClientId, reason: ::renet::DisconnectReason },
}

// ── Per-client flow control state ──

#[derive(Default)]
pub(crate) struct ChannelState {
    pub(crate) queue: VecDeque<Vec<u8>>,
    budget: usize,
}

#[derive(Default)]
pub(crate) struct ClientState {
    pub(crate) ordered: ChannelState,
    pub(crate) stream: ChannelState,
}

// ── Wrapper resource ──

/// Owns the renet server and transport. Game systems access this, never renet directly.
/// It has no socket until it is opened ([`ServerNet::open`]): a client
/// asking before then finds no server.
#[derive(Resource)]
pub struct ServerNet {
    server: RenetServer,
    transport: Option<Transport>,
    /// Where players ask to join, where this server is the world.
    login: Option<service::Host>,
    /// How many clients it takes at once.
    slots: usize,
    clients: HashMap<ClientId, ClientState>,
    /// Accumulator for rate-limiting send_packets calls to SEND_RATE Hz.
    send_timer: f32,
    /// Accumulator for periodic health checks.
    health_timer: f32,
}

impl ServerNet {
    /// A server taking `slots` clients at once, not yet open.
    fn new(slots: usize) -> Self {
        let mut config = ConnectionConfig::default();
        config.server_channels_config[Channel::Ordered as usize].max_memory_usage_bytes = ORDERED_MAX_MEMORY;
        config.server_channels_config[Channel::Stream as usize].max_memory_usage_bytes = STREAM_MAX_MEMORY;
        config.server_channels_config[Channel::Stream as usize].send_type = config.server_channels_config[Channel::Ordered as usize].send_type.clone();
        // They are sent in this order, for as many bytes as a flush may hold: in
        // a long frame the ground waits, and not what befalls the player on it
        config.server_channels_config.swap(Channel::Stream as usize, Channel::Ordered as usize);
        let server = RenetServer::new(config);

        Self {
            server,
            transport: None,
            login: None,
            slots,
            clients: HashMap::new(),
            send_timer: 0.0,
            health_timer: 0.0,
        }
    }

    /// Binds the socket, and from then on answers clients that hold a token
    /// of its own: a player the login service passes on, where this server
    /// is the world, and an admin's client on this machine, which makes one
    /// with the key kept here. Opened once.
    pub fn open(&mut self) {
        let port = common::network::port();
        let key = rand::random();
        let transport = Transport::open(port, self.slots, key).unwrap_or_else(|e| panic!("the server's port {port} is not to be had: {e}"));
        if let Err(e) = kept::write_key(port, &key) {
            warn!("no client on this machine can join but by the login service: its key could not be kept: {e}");
        }
        match kept::world(port).map(|world| (world, transport.ask_where_seen())) {
            Some((world, Ok(()))) => self.login = Some(service::Host::open(world, PROTOCOL_ID)),
            Some((_, Err(e))) => error!("no player can join: where the server is seen from cannot be asked: {e}"),
            None => info!("this server is not the world the login service knows: only an admin's client on this machine can join"),
        }
        self.transport = Some(transport);
        info!("answering clients on port {port}");
    }

    /// Lets in whoever has asked the login service to join: each is sent
    /// to, so the router lets it in, and answered with a token.
    fn let_in(&mut self) {
        let (Some(login), Some(transport)) = (&mut self.login, &mut self.transport) else { return };
        for (id, join) in login.asked() {
            let (Some(at), Some(identity)) = (transport.seen_at(), Identity::named(&join.provider, &join.name)) else { continue };
            match transport.token(at, identity) {
                Ok(token) => {
                    transport.punch(join.address);
                    login.answer(id, token);
                }
                Err(e) => error!("a player who asked to join could be made no token: {e}"),
            }
        }
    }

    // ── Send ──

    /// Sends `message` to `client_id` on `channel`, encoded for the wire:
    /// queued until the next send tick, under the client's per-tick byte
    /// budget for the channel.
    pub fn send(&mut self, client_id: ClientId, channel: Channel, message: &Do) -> usize {
        let bytes = encode(message);
        let sent = bytes.len();
        self.send_bytes(client_id, channel, bytes);
        sent
    }

    /// Sends `message` to every client of `clients` on `channel`, encoded
    /// once.
    pub fn send_each(&mut self, clients: impl IntoIterator<Item = ClientId>, channel: Channel, message: &Do) -> usize {
        let bytes = encode(message);
        let mut sent = 0;
        for client_id in clients {
            sent += bytes.len();
            self.send_bytes(client_id, channel, bytes.clone());
        }
        sent
    }

    /// Queues `bytes` for a client connected; one that is not is sent
    /// nothing.
    fn send_bytes(&mut self, client_id: ClientId, channel: Channel, bytes: Vec<u8>) {
        let Some(state) = self.clients.get_mut(&client_id) else { return };
        match channel {
            Channel::Ordered => state.ordered.queue.push_back(bytes),
            Channel::Stream => state.stream.queue.push_back(bytes),
        }
    }

    /// Drop every message queued for a client and not yet handed to the
    /// transport.
    pub fn drop_queued(&mut self, client_id: ClientId) {
        if let Some(state) = self.clients.get_mut(&client_id) {
            state.ordered.queue.clear();
            state.stream.queue.clear();
        }
    }

    // ── Receive ──

    pub fn receive_message(&mut self, client_id: ClientId, channel: Channel) -> Option<::renet::Bytes> {
        self.server.receive_message(client_id, channel)
    }

    // ── Connection state ──

    /// Who `client_id` said it was as it connected, where it said.
    pub fn identity(&self, client_id: ClientId) -> Option<Identity> {
        self.transport.as_ref()?.user_data(client_id).as_ref().and_then(Identity::from_user_data)
    }

    pub fn clients_id(&self) -> Vec<ClientId> {
        self.server.clients_id()
    }

    // ── Metrics ──

    pub fn network_info(&self, client_id: ClientId) -> Result<::renet::NetworkInfo, ()> {
        self.server.network_info(client_id).map_err(|_| ())
    }

    /// Peak buffer occupancy for a specific channel across all clients (0.0–1.0).
    pub fn peak_buffer_occupancy(&self, channel: Channel) -> f32 {
        let max_mem = match channel {
            Channel::Ordered => ORDERED_MAX_MEMORY,
            Channel::Stream => STREAM_MAX_MEMORY,
        };
        let mut peak = 0.0f32;
        for &client_id in self.clients.keys() {
            let available = self.server.channel_available_memory(client_id, channel);
            let used = max_mem.saturating_sub(available);
            let occupancy = used as f32 / max_mem as f32;
            peak = peak.max(occupancy);
        }
        peak
    }

    /// P95 outbound queue depth in bytes for a specific channel across all clients.
    pub(crate) fn p95_queue_depth(&self, get_queue: impl Fn(&ClientState) -> &VecDeque<Vec<u8>>) -> usize {
        if self.clients.is_empty() { return 0; }
        let mut depths: Vec<usize> = self.clients.values()
            .map(|s| get_queue(s).iter().map(|m| m.len()).sum())
            .collect();
        depths.sort_unstable();
        let idx = ((depths.len() as f32 * 0.95) as usize).min(depths.len() - 1);
        depths[idx]
    }

    // ── Internal ──

    /// Drain each channel independently with its own budget, that of `ticks`
    /// of sending.
    fn drain_queues(&mut self, ticks: usize) {
        for (&client_id, state) in &mut self.clients {
            Self::drain_channel(&mut self.server, client_id, Channel::Ordered, &mut state.ordered, BUDGET_ORDERED * ticks);
            Self::drain_channel(&mut self.server, client_id, Channel::Stream, &mut state.stream, BUDGET_STREAM * ticks);
        }
    }

    fn drain_channel(server: &mut RenetServer, client_id: ClientId, channel: Channel, ch: &mut ChannelState, budget: usize) {
        ch.budget = budget;
        let mut first = true;
        while let Some(message) = ch.queue.front() {
            let msg_size = message.len();
            if msg_size > ch.budget && !first {
                break;
            }
            first = false;
            ch.budget = ch.budget.saturating_sub(msg_size);
            let message = ch.queue.pop_front().expect("one is at the front");
            server.send_message(client_id, channel, message);
        }
    }

    /// Check buffer health for all clients. Returns IDs of clients to disconnect.
    fn check_health(&self) -> Vec<ClientId> {
        let mut stale = Vec::new();
        for &client_id in self.clients.keys() {
            for (ch, max_mem) in [
                (Channel::Ordered, ORDERED_MAX_MEMORY),
                (Channel::Stream, STREAM_MAX_MEMORY),
            ] {
                let threshold_bytes = (max_mem as f32 * HEALTH_THRESHOLD) as usize;
                let available = self.server.channel_available_memory(client_id, ch);
                if available < threshold_bytes {
                    info!("Health check: client {} channel {:?} has {}B available (threshold {}B) — disconnecting",
                        client_id, ch, available, threshold_bytes);
                    stale.push(client_id);
                    break;
                }
            }
        }
        stale
    }

    /// Drops a client: its queues, then its connection.
    pub fn disconnect(&mut self, client_id: ClientId) {
        self.clients.remove(&client_id);
        self.server.disconnect(client_id);
    }
}

// ── Plugin ──

pub struct NetworkPlugin;

impl Plugin for NetworkPlugin {
    fn build(&self, app: &mut App) {
        let slots = app.world().resource::<Settings>().get(Setting::PlayerSlots);
        app.insert_resource(ServerNet::new(slots as usize));
        app.add_systems(PreUpdate, net_receive);
        app.add_systems(PostUpdate, net_send);
    }
}

/// Process incoming packets and trigger connection events.
fn net_receive(mut net: ResMut<ServerNet>, mut commands: Commands, time: Res<Time>) {
    let ServerNet { ref mut server, transport: Some(ref mut transport), ref login, ref mut clients, .. } = *net else { return };
    let seen_at = transport.seen_at();
    transport.update(time.delta(), server);
    if let (Some(login), Some(at)) = (login, transport.seen_at().filter(|_| transport.seen_at() != seen_at)) {
        info!("the server is seen from outside on port {}: players may join", at.port());
        login.up();
    }
    server.update(time.delta());

    while let Some(event) = server.get_event() {
        match event {
            ServerEvent::ClientConnected { client_id } => {
                clients.entry(client_id).or_default();
                commands.trigger(NetServerEvent::ClientConnected { client_id });
            }
            ServerEvent::ClientDisconnected { client_id, reason } => {
                clients.remove(&client_id);
                commands.trigger(NetServerEvent::ClientDisconnected { client_id, reason });
            }
        }
    }
    net.let_in();
}

/// How many ticks of sending `timer`, the seconds since the last, holds, which
/// are taken off it: as many as a long frame ran over, and a second's at most.
/// A frame that sent one tick's whatever it took would starve every client as
/// frames grow long, and what is queued for them would grow without end.
fn ticks_due(timer: &mut f32) -> usize {
    let ticks = (*timer * SEND_RATE) as usize;
    *timer -= ticks as f32 / SEND_RATE;
    ticks.min(SEND_RATE as usize)
}

/// Rate-limited send: drain outbound queues up to budget, health check, flush packets.
fn net_send(mut net: ResMut<ServerNet>, time: Res<Time>) {
    if net.transport.is_none() {
        return;
    }
    net.send_timer += time.delta_secs();
    let ticks = ticks_due(&mut net.send_timer);
    if ticks == 0 {
        return;
    }
    net.drain_queues(ticks);

    // Periodic health check: disconnect clients whose buffer isn't draining
    net.health_timer += time.delta_secs();
    if net.health_timer >= HEALTH_CHECK_INTERVAL {
        net.health_timer -= HEALTH_CHECK_INTERVAL;
        let stale = net.check_health();
        for client_id in stale {
            net.disconnect(client_id);
        }
    }

    // Flush to wire — only on drain ticks, not every frame
    let ServerNet { ref mut server, transport: Some(ref mut transport), .. } = *net else { return };
    transport.send_packets(server);
}

/// `message` as it crosses the wire.
fn encode(message: &Do) -> Vec<u8> {
    bincode::serde::encode_to_vec(message, bincode::config::legacy()).unwrap()
}

#[cfg(test)]
mod tests {
    use std::{net::{Ipv4Addr, UdpSocket}, thread, time::{Duration, Instant, SystemTime}};

    use renetcode::{ClientAuthentication, ConnectToken, NetcodeClient};

    use super::*;

    /// Comes in as a player's client does, stays `STAY`, and says how long
    /// each part took and how much came that netcode has no use for.
    fn come(who: Identity) -> Result<(String, usize), String> {
        const STAY: Duration = Duration::from_secs(6);
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| e.to_string())?;
        let began = Instant::now();
        // The server says it is up a moment after it opens
        let token = loop {
            match service::join(&socket, who.provider(), who.name(), PROTOCOL_ID) {
                Err(service::Refusal::Down) if began.elapsed() < Duration::from_secs(25) => thread::sleep(Duration::from_millis(500)),
                answer => break answer.map_err(|refused| refused.to_string())?,
            }
        };
        let let_in = began.elapsed();
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap();
        let token = ConnectToken::read(&mut token.as_slice()).map_err(|e| e.to_string())?;
        let mut client = NetcodeClient::new(now, ClientAuthentication::Secure { connect_token: token }).map_err(|e| e.to_string())?;
        const TICK: Duration = Duration::from_millis(20);
        socket.set_read_timeout(Some(TICK)).unwrap();
        let mut packet = [0; 2048];
        let (mut connected, mut stray) = (None, 0);
        while connected.is_none_or(|at| began.elapsed() < at + STAY) {
            if client.is_connected() {
                connected.get_or_insert_with(|| began.elapsed());
            }
            if client.is_disconnected() || (connected.is_none() && began.elapsed() > Duration::from_secs(40)) {
                return Err(format!("let in after {let_in:.1?}, but not connected: {:?}", client.disconnect_reason()));
            }
            if let Some((packet, to)) = client.update(TICK) {
                socket.send_to(packet, to).map_err(|e| e.to_string())?;
            }
            if let Ok((length, from)) = socket.recv_from(&mut packet) {
                if from == client.server_addr() {
                    stray += (length < 18) as usize;
                    client.process_packet(&mut packet[..length]);
                }
            }
        }
        Ok((format!("let in after {let_in:.1?}, connected after {:.1?}", connected.unwrap()), stray))
    }

    /// A client is sent as much in a second whether that is many frames or few.
    #[test]
    fn long_frames_send_as_much_as_short_ones() {
        for frame in [0.004, 1.0 / 60.0, 0.1, 0.35] {
            let (mut timer, mut sent, mut gone) = (0.0, 0, 0.0f32);
            while gone < 20.0 {
                timer += frame;
                gone += frame;
                sent += ticks_due(&mut timer);
            }
            assert!((sent as f32 - gone * SEND_RATE).abs() <= 2.0, "{sent} in {gone} s of {frame} s frames");
        }
        let mut timer = 30.0;
        assert_eq!(ticks_due(&mut timer), SEND_RATE as usize, "one stalled does not send all it missed at once");
        assert!(timer < 1.0 / SEND_RATE);
    }

    /// The whole way in: out to the login service, and to the server by the
    /// address its router is seen at.
    #[test]
    #[ignore = "needs the login service, this machine to be its world, and no server up on it"]
    fn a_player_comes_in_through_the_login_service() {
        let world = kept::world(5000).expect("this machine is the world");
        let mut net = ServerNet::new(4);
        let transport = Transport::open(0, 4, rand::random()).unwrap();
        transport.ask_where_seen().unwrap();
        net.transport = Some(transport);
        net.login = Some(service::Host::open(world, PROTOCOL_ID));
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).insert_resource(net).add_systems(PreUpdate, net_receive);
        let who = Identity::Key(rand::random());
        let coming = thread::spawn(move || come(who));
        while !coming.is_finished() {
            app.update();
            thread::sleep(Duration::from_millis(5));
        }
        let (took, stray) = coming.join().unwrap().unwrap();
        println!("{took}, {stray} stray packets");
        assert!(stray <= 1, "one may cross the client's first on the way: {stray} did");
        let net = app.world().resource::<ServerNet>();
        assert_eq!(net.clients_id().into_iter().filter_map(|id| net.identity(id)).collect::<Vec<_>>(), [who]);
    }
}
