//! Where a UDP socket is seen from outside its router (STUN, RFC 8489): a
//! router gives each socket a port of its own choosing, and only someone
//! outside can say which.

use std::{
    io::ErrorKind,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs, UdpSocket},
    time::{Duration, Instant},
};

/// Public servers, each asked every time: any one of them is enough.
const SERVERS: [(&str, u16); 3] = [("stun.l.google.com", 19302), ("stun.cloudflare.com", 3478), ("stun1.l.google.com", 19302)];

const COOKIE: u32 = 0x2112_A442;
const HEADER: usize = 20;
const BINDING_REQUEST: u16 = 0x0001;
const BINDING_SUCCESS: u16 = 0x0101;
const XOR_MAPPED_ADDRESS: u16 = 0x0020;
const IPV4: u8 = 0x01;

/// How long a client waits for an answer before it asks again, and how
/// often it asks.
const WAIT: Duration = Duration::from_millis(700);
const TRIES: u32 = 4;

/// How often a server asks. A router forgets a socket that has sent
/// nothing for a while, some within 30 s, and gives it another port.
const KEEP_EVERY: Duration = Duration::from_secs(15);

/// A request for one socket's address, and the one thing that knows its
/// answers: what it is numbered by is drawn at random, so no one who has
/// not seen it can answer for the server asked.
#[derive(Clone, Copy)]
pub struct Request([u8; 12]);

impl Default for Request {
    fn default() -> Self {
        Self(rand::random())
    }
}

impl Request {
    fn packet(&self) -> [u8; HEADER] {
        let mut packet = [0; HEADER];
        packet[..2].copy_from_slice(&BINDING_REQUEST.to_be_bytes());
        packet[4..8].copy_from_slice(&COOKIE.to_be_bytes());
        packet[8..].copy_from_slice(&self.0);
        packet
    }

    /// Asks every server from `socket`, looking each up first, which
    /// blocks. Whether any was asked.
    fn send(&self, socket: &UdpSocket) -> bool {
        let packet = self.packet();
        let mut asked = false;
        for server in SERVERS {
            let Some(at) = server.to_socket_addrs().ok().and_then(|mut found| found.find(SocketAddr::is_ipv4)) else { continue };
            asked |= socket.send_to(&packet, at).is_ok();
        }
        asked
    }

    /// The address `packet` says the socket is seen at, where it answers
    /// this request.
    pub fn answered(&self, packet: &[u8]) -> Option<SocketAddrV4> {
        let word = |at: usize| Some(u16::from_be_bytes(packet.get(at..at + 2)?.try_into().ok()?));
        if word(0)? != BINDING_SUCCESS || packet.get(4..8)? != COOKIE.to_be_bytes() || packet.get(8..HEADER)? != self.0 {
            return None;
        }
        let mut at = HEADER;
        loop {
            let (kind, length) = (word(at)?, word(at + 2)? as usize);
            let value = packet.get(at + 4..at + 4 + length)?;
            if kind == XOR_MAPPED_ADDRESS && length == 8 && value[1] == IPV4 {
                let port = u16::from_be_bytes([value[2], value[3]]) ^ (COOKIE >> 16) as u16;
                let ip = u32::from_be_bytes([value[4], value[5], value[6], value[7]]) ^ COOKIE;
                return Some(SocketAddrV4::new(Ipv4Addr::from(ip), port));
            }
            // Each attribute is padded to four bytes
            at += 4 + length.next_multiple_of(4);
        }
    }
}

/// The address `socket` is seen at from outside, or none where no server
/// answers. Blocks, and takes whatever else comes to the socket meanwhile:
/// for one not yet in use.
pub fn ask(socket: &UdpSocket) -> Option<SocketAddrV4> {
    let request = Request::default();
    let mut packet = [0; 512];
    let mut found = None;
    'asking: for _ in 0..TRIES {
        if !request.send(socket) {
            break;
        }
        let until = Instant::now() + WAIT;
        while let Some(left) = until.checked_duration_since(Instant::now()).filter(|left| !left.is_zero()) {
            socket.set_read_timeout(Some(left)).ok()?;
            match socket.recv_from(&mut packet) {
                Ok((length, _)) => {
                    found = request.answered(&packet[..length]);
                    if found.is_some() {
                        break 'asking;
                    }
                }
                // Windows tells a socket so when what it sent found no one
                Err(e) if e.kind() == ErrorKind::ConnectionReset => {}
                Err(_) => break,
            }
        }
    }
    socket.set_read_timeout(None).ok()?;
    found
}

/// Asks where `socket` is seen from for as long as the program runs, often
/// enough that its router keeps its place, on a thread of its own. The
/// answers come to the socket among all else, for whoever reads it to know
/// by [`Request::answered`].
pub fn keep_asking(socket: UdpSocket, request: Request) {
    std::thread::spawn(move || loop {
        request.send(&socket);
        std::thread::sleep(KEEP_EVERY);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An answer to `request` with `attributes` after its header.
    fn answer(request: &Request, attributes: &[u8]) -> Vec<u8> {
        let mut packet = request.packet().to_vec();
        packet[..2].copy_from_slice(&BINDING_SUCCESS.to_be_bytes());
        packet[2..4].copy_from_slice(&(attributes.len() as u16).to_be_bytes());
        packet.extend(attributes);
        packet
    }

    /// The example of RFC 5769, 2.2: 192.0.2.1:32853.
    const MAPPED: [u8; 12] = [0x00, 0x20, 0x00, 0x08, 0x00, 0x01, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43];

    #[test]
    fn an_answer_says_where_the_socket_is_seen() {
        let request = Request::default();
        let at = Some("192.0.2.1:32853".parse().unwrap());
        assert_eq!(request.answered(&answer(&request, &MAPPED)), at);
        // Behind another attribute, of a length that is padded
        let mut after = vec![0x80, 0x22, 0x00, 0x05, b'h', b'e', b'l', b'l', b'o', 0, 0, 0];
        after.extend(MAPPED);
        assert_eq!(request.answered(&answer(&request, &after)), at);
    }

    #[test]
    fn what_answers_no_request_of_ours_says_nothing() {
        let request = Request::default();
        let whole = answer(&request, &MAPPED);
        assert_eq!(Request::default().answered(&whole), None, "another's");
        assert_eq!(request.answered(&request.packet()), None, "a request");
        assert_eq!(request.answered(&answer(&request, &[])), None, "one naming no address");
        for cut in 0..whole.len() {
            assert_eq!(request.answered(&whole[..cut]), None, "cut short at {cut}");
        }
    }
}
