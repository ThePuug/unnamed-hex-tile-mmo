//! The server's game socket: netcode's connections over it, and what else
//! comes to it and goes from it. It is one socket because a router gives
//! each its own place outside: the server learns where this one is seen
//! from, and opens the router to a client about to come, from the socket
//! the client then comes to.
//!
//! No one connects without a token sealed with this server's key
//! ([`Transport::token`]). The server makes one for a player the login
//! service passes on; whoever may read the key on this machine makes its
//! own.

use std::{
    io::{self, ErrorKind},
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket},
    time::{Duration, SystemTime},
};

use ::renet::{ClientId, RenetServer};
use common::network::{Identity, PROTOCOL_ID};
use login::{kept::KEY_BYTES, stun};
use renetcode::{ConnectToken, NetcodeServer, ServerAuthentication, ServerConfig, ServerResult};

/// Room for the largest packet there is. Windows fails a read of one there
/// is no room for, and anyone may send any.
const PACKET_BYTES: usize = 1 << 16;

/// How long a token lets its player begin to connect, and how long a
/// connection stands with nothing heard on it.
const TOKEN_SECONDS: u64 = 60;
const TIMEOUT_SECONDS: i32 = 15;

/// How many times at most a client about to come is sent to, and how far
/// apart: one that leaves the router is enough, and once the client is
/// heard no more go, since netcode there takes each for a broken packet.
const PUNCHES: u32 = 10;
const PUNCH_EVERY: Duration = Duration::from_millis(500);
/// How many are sent to at once. Whoever asks to join names where to send,
/// so what a flood of them can have sent is bounded.
const PUNCHED_AT_ONCE: usize = 32;

/// How much may wait on the socket to be read, in bytes.
const RECEIVED: usize = 8 << 20;

pub struct Transport {
    socket: UdpSocket,
    netcode: NetcodeServer,
    packet: Box<[u8]>,
    key: [u8; KEY_BYTES],
    asking: stun::Request,
    /// Where the socket is seen from outside, once that is known.
    seen_at: Option<SocketAddrV4>,
    /// Who is being sent to before they come, and how many times yet.
    punched: Vec<(SocketAddrV4, u32)>,
    since_punch: Duration,
}

impl Transport {
    /// Binds `port` for `slots` clients whose tokens are sealed with `key`.
    pub fn open(port: u16, slots: usize, key: [u8; KEY_BYTES]) -> io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?;
        socket.set_nonblocking(true)?;
        // It is read once a frame. What the system holds till then, 64 KB on
        // Windows, a few hundred clients fill within one long frame, and what
        // is lost comes again later, all at once.
        socket2::SockRef::from(&socket).set_recv_buffer_size(RECEIVED)?;
        let netcode = NetcodeServer::new(ServerConfig {
            current_time: now(),
            max_clients: slots,
            protocol_id: PROTOCOL_ID,
            public_addresses: vec![here(socket.local_addr()?.port())],
            authentication: ServerAuthentication::Secure { private_key: key },
        });
        Ok(Self { socket, netcode, packet: vec![0; PACKET_BYTES].into(), key, asking: stun::Request::default(), seen_at: None, punched: Vec::new(), since_punch: Duration::ZERO })
    }

    /// Asks from here on where the socket is seen from ([`Self::seen_at`]).
    pub fn ask_where_seen(&self) -> io::Result<()> {
        stun::keep_asking(self.socket.try_clone()?, self.asking);
        Ok(())
    }

    /// Where the socket is seen from outside its router, or none until an
    /// answer has come.
    pub fn seen_at(&self) -> Option<SocketAddrV4> {
        self.seen_at
    }

    /// A token that lets the player `identity` connect to the server at
    /// `at`, good for a minute and for one client.
    pub fn token(&self, at: SocketAddrV4, identity: Identity) -> Result<Vec<u8>, String> {
        let here = here(self.socket.local_addr().map_err(|e| e.to_string())?.port());
        token(vec![at.into(), here], identity, &self.key)
    }

    /// Sends to `client`, which is about to come, so that the router lets
    /// it in.
    pub fn punch(&mut self, client: SocketAddrV4) {
        if self.punched.len() < PUNCHED_AT_ONCE {
            self.punched.push((client, PUNCHES));
            self.since_punch = PUNCH_EVERY;
        }
    }

    fn send_punches(&mut self, passed: Duration) {
        self.since_punch += passed;
        if self.punched.is_empty() || self.since_punch < PUNCH_EVERY {
            return;
        }
        self.since_punch = Duration::ZERO;
        for (client, left) in &mut self.punched {
            // One lost is as one the client's own router drops
            let _ = self.socket.send_to(&[0], *client);
            *left -= 1;
        }
        self.punched.retain(|&(_, left)| left > 0);
    }

    /// Takes everything that has come to the socket, `passed` after the
    /// last call. Nothing that comes stops the server, whoever sent it.
    pub fn update(&mut self, passed: Duration, server: &mut RenetServer) {
        self.netcode.update(passed);
        self.send_punches(passed);
        loop {
            match self.socket.recv_from(&mut self.packet) {
                Ok((length, from)) => {
                    self.punched.retain(|&(client, _)| from != client.into());
                    let packet = &mut self.packet[..length];
                    if let Some(at) = self.asking.answered(packet) {
                        self.seen_at = Some(at);
                    } else {
                        follow(self.netcode.process_packet(from, packet), &self.socket, server);
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => break,
                // Windows tells a socket so when what it sent found no one
                Err(e) if e.kind() == ErrorKind::ConnectionReset => continue,
                Err(e) => {
                    bevy::log::warn!("the game socket could not be read: {e}");
                    break;
                }
            }
        }
        for client_id in self.netcode.clients_id() {
            follow(self.netcode.update_client(client_id), &self.socket, server);
        }
        for client_id in server.disconnections_id() {
            follow(self.netcode.disconnect(client_id), &self.socket, server);
        }
    }

    /// Sends each client what the server has for it.
    pub fn send_packets(&mut self, server: &mut RenetServer) {
        for client_id in server.clients_id() {
            for packet in server.get_packets_to_send(client_id).unwrap_or_default() {
                match self.netcode.generate_payload_packet(client_id, &packet) {
                    Ok((to, sealed)) => send(&self.socket, sealed, to),
                    Err(e) => {
                        bevy::log::error!("a packet for client {client_id} could not be sealed: {e}");
                        break;
                    }
                }
            }
        }
    }

    /// What the token `client_id` connected with says of it.
    pub fn user_data(&self, client_id: ClientId) -> Option<[u8; 256]> {
        self.netcode.user_data(client_id)
    }
}

/// The address every token names beside where its client is to go: netcode
/// refuses one that names none the server was made with, and where the
/// server is seen from is learned after and may change.
fn here(port: u16) -> SocketAddr {
    (Ipv4Addr::LOCALHOST, port).into()
}

fn token(to: Vec<SocketAddr>, identity: Identity, key: &[u8; KEY_BYTES]) -> Result<Vec<u8>, String> {
    let token = ConnectToken::generate(now(), PROTOCOL_ID, TOKEN_SECONDS, rand::random(), TIMEOUT_SECONDS, to, Some(&identity.user_data()), key).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    token.write(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn now() -> Duration {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).expect("the clock is past 1970")
}

fn send(socket: &UdpSocket, packet: &[u8], to: SocketAddr) {
    if let Err(e) = socket.send_to(packet, to) {
        bevy::log::warn!("a packet to {to} was not sent: {e}");
    }
}

/// Does what netcode makes of a packet or of the time passing.
fn follow(result: ServerResult, socket: &UdpSocket, server: &mut RenetServer) {
    match result {
        ServerResult::None => {}
        ServerResult::PacketToSend { payload, addr } => send(socket, payload, addr),
        ServerResult::Payload { client_id, payload } => {
            if let Err(e) = server.process_packet_from(payload, client_id) {
                bevy::log::error!("a packet of client {client_id} could not be taken: {e}");
            }
        }
        ServerResult::ClientConnected { client_id, addr, payload, .. } => {
            server.add_connection(client_id);
            send(socket, payload, addr);
        }
        ServerResult::ClientDisconnected { client_id, addr, payload } => {
            server.remove_connection(client_id);
            if let Some(payload) = payload {
                send(socket, payload, addr);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use ::renet::{ConnectionConfig, RenetClient};
    use renetcode::{ClientAuthentication, NetcodeClient};

    use super::*;

    const WHO: Identity = Identity::Key(*b"0123456789abcdef");
    const KEY: [u8; KEY_BYTES] = [7; KEY_BYTES];
    const TICK: Duration = Duration::from_millis(100);

    /// A server on a port of its own, and what connecting to it with what
    /// `with` makes comes to: who the server says the client is.
    fn connect(with: impl FnOnce(&Transport, SocketAddrV4) -> ClientAuthentication) -> Option<Identity> {
        let mut server = RenetServer::new(ConnectionConfig::default());
        let mut transport = Transport::open(0, 4, KEY).unwrap();
        let at = SocketAddrV4::new(Ipv4Addr::LOCALHOST, transport.socket.local_addr().unwrap().port());
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
        let mut client = NetcodeClient::new(now(), with(&transport, at)).ok()?;
        for _ in 0..20 {
            if let Some((packet, to)) = client.update(TICK) {
                socket.send_to(packet, to).unwrap();
            }
            std::thread::sleep(Duration::from_millis(1));
            transport.update(TICK, &mut server);
            let mut packet = [0; PACKET_BYTES];
            while let Ok((length, _)) = socket.recv_from(&mut packet) {
                client.process_packet(&mut packet[..length]);
            }
        }
        let connected = server.clients_id();
        assert_eq!(connected.len(), client.is_connected() as usize, "both ends agree");
        connected.first().and_then(|&id| transport.user_data(id)).and_then(|data| Identity::from_user_data(&data))
    }

    fn holding(bytes: Vec<u8>) -> ClientAuthentication {
        ClientAuthentication::Secure { connect_token: ConnectToken::read(&mut bytes.as_slice()).unwrap() }
    }

    #[test]
    fn a_token_lets_its_player_in() {
        assert_eq!(connect(|server, at| holding(server.token(at, WHO).unwrap())), Some(WHO));
    }

    #[test]
    fn no_one_comes_in_without_a_token_of_this_server() {
        let unsealed = |_: &Transport, at: SocketAddrV4| ClientAuthentication::Unsecure { protocol_id: PROTOCOL_ID, client_id: 1, server_addr: at.into(), user_data: Some(WHO.user_data()) };
        assert_eq!(connect(unsealed), None, "one made as before there were tokens");
        assert_eq!(connect(|_, at| holding(token(vec![at.into()], WHO, &[8; KEY_BYTES]).unwrap())), None, "one sealed with another key");
    }

    /// A client about to come hears from the socket it will come to.
    #[test]
    fn a_client_is_sent_to_before_it_comes() {
        let mut server = RenetServer::new(ConnectionConfig::default());
        let mut transport = Transport::open(0, 4, KEY).unwrap();
        let client = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let SocketAddr::V4(at) = client.local_addr().unwrap() else { unreachable!() };
        transport.punch(at);
        for _ in 0..PUNCHES + 5 {
            transport.update(PUNCH_EVERY, &mut server);
        }
        assert!(transport.punched.is_empty(), "and then no more");
        let (_, from) = client.recv_from(&mut [0; 8]).unwrap();
        assert_eq!(from.port(), transport.socket.local_addr().unwrap().port());
    }

    /// One that has come is sent nothing more but what netcode sends it.
    #[test]
    fn a_client_that_has_come_is_punched_to_no_more() {
        let mut server = RenetServer::new(ConnectionConfig::default());
        let mut transport = Transport::open(0, 4, KEY).unwrap();
        let client = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let SocketAddr::V4(at) = client.local_addr().unwrap() else { unreachable!() };
        let other = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 9);
        transport.punch(at);
        transport.punch(other);
        client.send_to(&[1; 40], (Ipv4Addr::LOCALHOST, transport.socket.local_addr().unwrap().port())).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        transport.update(TICK, &mut server);
        assert_eq!(transport.punched.iter().map(|&(client, _)| client).collect::<Vec<_>>(), [other]);
    }

    /// Anyone may send the server anything.
    #[test]
    fn what_is_no_packet_of_netcodes_is_passed_over() {
        let mut server = RenetServer::new(ConnectionConfig::default());
        let mut transport = Transport::open(0, 4, KEY).unwrap();
        let at = (Ipv4Addr::LOCALHOST, transport.socket.local_addr().unwrap().port());
        let stranger = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        for length in [0, 1, 20, 1_400, 65_000] {
            stranger.send_to(&vec![0xAB; length], at).unwrap();
        }
        std::thread::sleep(Duration::from_millis(20));
        transport.update(TICK, &mut server);
        assert_eq!(transport.socket.recv_from(&mut [0; PACKET_BYTES]).unwrap_err().kind(), ErrorKind::WouldBlock, "all of it was read");
        assert!(server.clients_id().is_empty());
    }

    /// `RenetClient` is what a client drives over its connection: that a
    /// token's client is one renet knows is the connection's whole use.
    #[test]
    fn what_a_client_says_reaches_the_server() {
        let mut server = RenetServer::new(ConnectionConfig::default());
        let mut transport = Transport::open(0, 4, KEY).unwrap();
        let at = SocketAddrV4::new(Ipv4Addr::LOCALHOST, transport.socket.local_addr().unwrap().port());
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
        let mut netcode = NetcodeClient::new(now(), holding(transport.token(at, WHO).unwrap())).unwrap();
        let mut client = RenetClient::new(ConnectionConfig::default());
        client.send_message(2u8, b"hello".to_vec());
        for _ in 0..20 {
            if let Some((packet, to)) = netcode.update(TICK) {
                socket.send_to(packet, to).unwrap();
            }
            if netcode.is_connected() {
                client.set_connected();
                for packet in client.get_packets_to_send() {
                    let (to, sealed) = netcode.generate_payload_packet(&packet).unwrap();
                    socket.send_to(sealed, to).unwrap();
                }
            }
            std::thread::sleep(Duration::from_millis(1));
            transport.update(TICK, &mut server);
            let mut packet = [0; PACKET_BYTES];
            while let Ok((length, _)) = socket.recv_from(&mut packet) {
                netcode.process_packet(&mut packet[..length]);
            }
        }
        let client_id = server.clients_id()[0];
        assert_eq!(server.receive_message(client_id, 2u8).as_deref(), Some(b"hello".as_slice()));
    }
}
