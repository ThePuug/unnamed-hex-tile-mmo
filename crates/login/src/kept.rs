//! What a server keeps in its folder on its own machine, a file to each
//! port, so a second server beside the first is neither the world nor
//! confused with it.

use std::{fs, io, path::PathBuf};

/// The length of the key a server's connect tokens are sealed with.
pub const KEY_BYTES: usize = 32;

fn file(stem: &str, port: u16) -> Option<PathBuf> {
    user_data::folder("server").map(|folder| folder.join(format!("{stem}-{port}")))
}

/// Keeps the key of the server that has just opened on `port`, in place of
/// the last one's.
pub fn write_key(port: u16, key: &[u8; KEY_BYTES]) -> io::Result<()> {
    let file = file("key", port).ok_or_else(|| io::Error::other("no data folder"))?;
    fs::create_dir_all(file.parent().expect("a file in a folder"))?;
    fs::write(file, key)
}

/// The server last opened on this machine, on `port` where that is given:
/// its port and its key, or none where none was. Whoever can read it may
/// enter without the login service, as any player.
pub fn last_opened(port: Option<u16>) -> Option<(u16, [u8; KEY_BYTES])> {
    let read = |port| Some((port, fs::read(file("key", port)?).ok()?.try_into().ok()?));
    if let Some(port) = port {
        return read(port);
    }
    let opened = |entry: fs::DirEntry| Some((entry.metadata().ok()?.modified().ok()?, entry.file_name().to_str()?.strip_prefix("key-")?.parse().ok()?));
    let (_, port) = fs::read_dir(user_data::folder("server")?).ok()?.flatten().filter_map(opened).max()?;
    read(port)
}

/// The secret by which the login service knows the server on `port` for
/// the world, or none where it is not the world and no player is sent to
/// it.
pub fn world(port: u16) -> Option<String> {
    let secret = fs::read_to_string(file("world", port)?).ok()?.trim().to_owned();
    (secret.len() == 64 && secret.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(secret)
}
