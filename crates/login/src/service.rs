//! What the client and the server say to the login service. Everything
//! here blocks, so it is said from threads: the server's are [`Host`]'s
//! own, a client calls [`join`] from one.
//!
//! The service is one function, which takes a client's ask to join, and
//! one database, through which it passes the ask to the server and the
//! answer back. The server's part of the database is under its secret,
//! which its rules let no one read or write who does not know it.

use std::{
    fmt,
    io::{BufRead, BufReader, ErrorKind},
    net::{SocketAddrV4, UdpSocket},
    sync::{mpsc, Mutex},
    time::Duration,
};

use base64::{prelude::BASE64_STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::stun;

/// Where a client asks to join (`firebase/functions/index.js`).
const JOIN: &str = "https://europe-west1-yasno-games.cloudfunctions.net/join";
/// The database the server hears it from (`firebase/database.rules.json`).
const DATABASE: &str = "https://yasno-games-default-rtdb.europe-west1.firebasedatabase.app";

/// How long a client waits on the service: longer than the service waits
/// on the server, so the client is told why it was not let in.
const JOIN_TIMEOUT: Duration = Duration::from_secs(25);
/// How long the server waits on anything it says to the service.
const SAY_TIMEOUT: Duration = Duration::from_secs(10);
/// How often the server says it is up. The service holds one it has
/// not heard from in three of these to be down.
const UP_EVERY: Duration = Duration::from_secs(30);
/// How long the server listens before it asks to listen anew: a connection
/// gone dead says nothing of it.
const LISTEN_FOR: Duration = Duration::from_secs(300);
/// The wait before listening again after a failure, twice as long after
/// each one more, up to the last.
const AGAIN_FIRST: Duration = Duration::from_secs(1);
const AGAIN_CAP: Duration = Duration::from_secs(60);

/// A client's ask to join: the player it is, by the provider vouching for
/// it and that provider's name for it, where its game socket is seen from,
/// and the protocol it speaks.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Join {
    pub provider: String,
    pub name: String,
    pub address: SocketAddrV4,
    pub protocol: u64,
}

/// Why a client was not let in.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    /// Nothing outside answers.
    NoWayOut,
    /// No server is up, or the one that was does not answer.
    Down,
    /// The service's door is shut (`crate::door`).
    Shut,
    /// The server speaks another protocol.
    OutOfDate,
    /// The service could not be asked, or did not answer as it should.
    Unreachable(String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Refusal::NoWayOut => write!(f, "There is no way out to the internet from here"),
            Refusal::Down => write!(f, "The world is down"),
            Refusal::Shut => write!(f, "The world is not open to players"),
            Refusal::OutOfDate => write!(f, "This version of the game is out of date"),
            Refusal::Unreachable(why) => write!(f, "The login service cannot be reached: {why}"),
        }
    }
}

fn agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(timeout)).http_status_as_error(false).build().into()
}

/// What the function answers: a token, or why there is none.
#[derive(Deserialize)]
struct Answer {
    token: Option<String>,
    refused: Option<String>,
}

fn let_in(answer: Answer) -> Result<Vec<u8>, Refusal> {
    match (answer.token, answer.refused.as_deref()) {
        (Some(token), _) => BASE64_STANDARD.decode(token).map_err(|e| Refusal::Unreachable(e.to_string())),
        (None, Some("down")) => Err(Refusal::Down),
        (None, Some("protocol")) => Err(Refusal::OutOfDate),
        (None, refused) => Err(Refusal::Unreachable(refused.unwrap_or("it says neither yes nor no").to_owned())),
    }
}

/// Asks to join the world as the player `provider` knows as `name`, and
/// gives the connect token the server answers with, by which `socket`, not
/// yet in use, and no other can then connect: the server's router is open
/// to that one.
pub fn join(socket: &UdpSocket, provider: &str, name: String, protocol: u64) -> Result<Vec<u8>, Refusal> {
    let address = stun::ask(socket).ok_or(Refusal::NoWayOut)?;
    let join = Join { provider: provider.to_owned(), name, address, protocol };
    let unreachable = |e: ureq::Error| Refusal::Unreachable(e.to_string());
    let mut response = agent(JOIN_TIMEOUT).post(JOIN).send_json(join).map_err(unreachable)?;
    let status = response.status();
    // Google's own answer: the function gives no such status
    if status == 403 {
        return Err(Refusal::Shut);
    }
    let answer = response.body_mut().read_json().map_err(|e| Refusal::Unreachable(format!("{status}: {e}")))?;
    let token = let_in(answer)?;
    empty(socket).map_err(|e| Refusal::Unreachable(e.to_string()))?;
    Ok(token)
}

/// Takes what has come to `socket` off it: what the server sent to open
/// its router, and STUN's later answers, are nothing to netcode.
fn empty(socket: &UdpSocket) -> std::io::Result<()> {
    socket.set_nonblocking(true)?;
    // Windows gives some of it as errors, each taking one off
    for _ in 0..64 {
        if socket.recv_from(&mut [0; 512]).is_err_and(|e| e.kind() == ErrorKind::WouldBlock) {
            break;
        }
    }
    socket.set_nonblocking(false)
}

enum Say {
    Up,
    Answer { id: String, token: Vec<u8> },
}

/// The server's end of the service: it says that the world is up and hears
/// who asks to join, for as long as the program runs.
pub struct Host {
    asked: Mutex<mpsc::Receiver<(String, Join)>>,
    say: mpsc::Sender<Say>,
}

impl Host {
    /// Listens as the world `secret` names, speaking `protocol`. No client
    /// is sent here until the service is told it may be ([`Self::up`]).
    pub fn open(secret: String, protocol: u64) -> Self {
        let world = format!("{DATABASE}/worlds/{secret}");
        let (hears, asked) = mpsc::channel();
        let (say, says) = mpsc::channel();
        std::thread::spawn({
            let world = world.clone();
            move || listen(&world, &hears)
        });
        std::thread::spawn(move || speak(&world, protocol, &says));
        Self { asked: Mutex::new(asked), say }
    }

    /// Who has asked to join since the last call, each by what its answer
    /// is given to.
    pub fn asked(&mut self) -> Vec<(String, Join)> {
        self.asked.get_mut().expect("nothing panics holding it").try_iter().collect()
    }

    /// The server knows where it is seen from, and can be joined from here
    /// on.
    pub fn up(&self) {
        let _ = self.say.send(Say::Up);
    }

    /// Lets in whoever asked as `id`, with `token`.
    pub fn answer(&self, id: String, token: Vec<u8>) {
        let _ = self.say.send(Say::Answer { id, token });
    }
}

/// Says what the server has to say, and that it is up again whenever that
/// grows old, until the server is gone.
fn speak(world: &str, protocol: u64, says: &mpsc::Receiver<Say>) {
    let agent = agent(SAY_TIMEOUT);
    // The path names the secret, and is in no error that is logged
    let put = |path: String, value: Value| match agent.put(format!("{world}/{path}.json")).send_json(value) {
        Ok(response) if response.status().is_success() => true,
        Ok(response) => {
            log::warn!("the login service refuses what the server says: {}", response.status());
            false
        }
        Err(e) => {
            log::warn!("the login service does not hear the server: {}", without(world, &e.to_string()));
            false
        }
    };
    let mut up = false;
    loop {
        match says.recv_timeout(UP_EVERY) {
            Ok(Say::Answer { id, token }) => {
                put(format!("answers/{id}"), json!({ "token": BASE64_STANDARD.encode(token) }));
                continue;
            }
            Ok(Say::Up) => up = true,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        if up {
            // The database puts its own time in, the clock its age is told by
            put("up".to_owned(), json!({ "protocol": protocol, "at": { ".sv": "timestamp" } }));
        }
    }
}

/// Hears who asks to join, listening anew whenever the last connection
/// ends, until no one hears of it.
fn listen(world: &str, hears: &mpsc::Sender<(String, Join)>) {
    let mut wait = AGAIN_FIRST;
    loop {
        match hear(world, hears) {
            Ok(true) => wait = AGAIN_FIRST,
            Ok(false) => return,
            Err(e) => {
                log::warn!("the login service is not heard, listening again in {wait:?}: {}", without(world, &e));
                std::thread::sleep(wait);
                wait = (wait * 2).min(AGAIN_CAP);
            }
        }
    }
}

/// One connection's worth of listening. Every ask not yet answered comes
/// first, so none is lost between two. Whether anyone still hears.
fn hear(world: &str, hears: &mpsc::Sender<(String, Join)>) -> Result<bool, String> {
    let mut response = agent(LISTEN_FOR).get(format!("{world}/joins.json")).header("Accept", "text/event-stream").call().map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(response.status().to_string());
    }
    log::debug!("the login service is heard");
    let mut kind = String::new();
    for line in BufReader::new(response.body_mut().as_reader()).lines() {
        let line = match line {
            Ok(line) => line,
            // Its time is up, which is how each one ends
            Err(e) if e.get_ref().and_then(|e| e.downcast_ref()).is_some_and(|e| matches!(e, ureq::Error::Timeout(_))) => return Ok(true),
            Err(e) => return Err(e.to_string()),
        };
        if let Some(event) = line.strip_prefix("event:") {
            kind = event.trim().to_owned();
        } else if let Some(data) = line.strip_prefix("data:") {
            for asked in joins(&kind, data.trim())? {
                if hears.send(asked).is_err() {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}

/// Who asks to join by one event of the database's stream, `kind` and its
/// `data`: a change says what now stands at a path, the whole list at its
/// root and one ask under its own id. One taken off the list says nothing.
fn joins(kind: &str, data: &str) -> Result<Vec<(String, Join)>, String> {
    #[derive(Deserialize)]
    struct Change {
        path: String,
        data: Value,
    }
    match kind {
        "put" | "patch" => {}
        "cancel" | "auth_revoked" => return Err(format!("the database ends it: {kind}")),
        _ => return Ok(Vec::new()),
    }
    let Change { path, data } = serde_json::from_str(data).map_err(|e| e.to_string())?;
    let stands = match (path.trim_matches('/'), data) {
        ("", Value::Object(all)) => all.into_iter().collect(),
        ("", _) => Vec::new(),
        (id, ask) => vec![(id.to_owned(), ask)],
    };
    // An id becomes part of a path: one that is anything else is no one's
    let named = |id: &str| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric());
    Ok(stands.into_iter().filter(|(id, _)| named(id)).filter_map(|(id, ask)| Some((id, serde_json::from_value(ask).ok()?))).collect())
}

/// `said` with the world's address, which holds its secret, taken out.
fn without(world: &str, said: &str) -> String {
    let secret = world.rsplit('/').next().unwrap_or(world);
    said.replace(secret, "<world>")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(name: &str) -> (Value, Join) {
        let join = Join { provider: "key".into(), name: name.into(), address: "192.0.2.1:4000".parse().unwrap(), protocol: 8 };
        (serde_json::to_value(&join).unwrap(), join)
    }

    #[test]
    fn an_ask_is_heard_as_it_comes_and_from_the_list_of_those_waiting() {
        let ((a, asked_a), (b, asked_b)) = (ask("aa"), ask("bb"));
        let one = json!({ "path": "/id1", "data": a }).to_string();
        assert_eq!(joins("put", &one), Ok(vec![("id1".into(), asked_a.clone())]));
        let all = json!({ "path": "/", "data": { "id1": a, "id2": b } }).to_string();
        assert_eq!(joins("put", &all), Ok(vec![("id1".into(), asked_a), ("id2".into(), asked_b)]));
    }

    #[test]
    fn what_is_no_ask_is_passed_over() {
        let (a, _) = ask("aa");
        for nothing in [
            json!({ "path": "/", "data": null }),
            json!({ "path": "/id1", "data": null }),
            json!({ "path": "/id1/address", "data": "192.0.2.1:4000" }),
            json!({ "path": "/id1", "data": { "name": "aa" } }),
            json!({ "path": "/a%2Fb", "data": a }),
        ] {
            assert_eq!(joins("put", &nothing.to_string()), Ok(vec![]), "{nothing}");
        }
        assert_eq!(joins("keep-alive", "null"), Ok(vec![]));
        assert!(joins("cancel", "null").is_err());
    }

    #[test]
    fn an_answer_is_a_token_or_why_there_is_none() {
        let answer = |json: Value| let_in(serde_json::from_value(json).unwrap());
        assert_eq!(answer(json!({ "token": "AQID" })), Ok(vec![1, 2, 3]));
        assert_eq!(answer(json!({ "refused": "down" })), Err(Refusal::Down));
        assert_eq!(answer(json!({ "refused": "protocol" })), Err(Refusal::OutOfDate));
        assert!(matches!(answer(json!({})), Err(Refusal::Unreachable(_))));
    }

    #[test]
    fn the_secret_is_in_nothing_that_is_logged() {
        let said = without("https://db.example/worlds/abc123", "https://db.example/worlds/abc123/up.json: timeout");
        assert!(!said.contains("abc123"), "{said}");
    }
}
