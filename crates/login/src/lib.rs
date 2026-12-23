//! How a client finds the server and is let in, wherever the two stand.
//!
//! The server is behind a router like any player, so no one can reach it
//! until it has sent to them first. Each side asks a public server where
//! its own game socket is seen from ([`stun`]). The server tells the login
//! service where it stands, and hears from it who asks to join
//! ([`service::Host`]); a client asks to join ([`service::join`]). The
//! server sends to the client, which opens its router to it, and answers
//! with a connect token; the client connects with that, straight to the
//! server. The service passes messages and decides nothing: who a player
//! is and the key tokens are sealed with never leave the server.
//!
//! The service is `firebase/`: one function and a database's rules. Whether
//! anyone may ask it is its [`door`].
//!
//! What a server keeps on its own machine is in [`kept`]: the secret that
//! says it is the world, and the key an admin's client there makes itself
//! a token with, asking no one.

pub mod door;
pub mod kept;
pub mod service;
pub mod stun;
