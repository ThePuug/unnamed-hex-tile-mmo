//! Installing the sampled banks from the window: a `music-banks` archive
//! dropped on it is unpacked into `music::banks::folder` on a thread of
//! its own, and the worker reloads the bank once it is in. On a phone the
//! release this player plays on is fetched there instead.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use music::banks::install;

pub enum Install {
    #[cfg(target_os = "android")]
    Downloading { done: u64, total: u64 },
    Unpacking { done: u64, total: u64 },
    Failed(String),
    Installed,
}

/// Unpacks `archive` into `folder` on its own thread, reporting into the
/// returned state.
pub fn spawn_install(archive: PathBuf, folder: PathBuf) -> Arc<Mutex<Install>> {
    let state = Arc::new(Mutex::new(Install::Unpacking { done: 0, total: 0 }));
    let report = state.clone();
    std::thread::spawn(move || {
        let end = match install(&archive, &folder, |done, total| *report.lock().unwrap() = Install::Unpacking { done, total }) {
            Ok(()) => Install::Installed,
            Err(e) => Install::Failed(e),
        };
        *report.lock().unwrap() = end;
    });
    state
}

/// Fetches the release into `folder` on its own thread, reporting into the
/// returned state.
#[cfg(target_os = "android")]
pub fn spawn_fetch(folder: PathBuf) -> Arc<Mutex<Install>> {
    use music::fetch::{fetch, Fetching};
    let state = Arc::new(Mutex::new(Install::Downloading { done: 0, total: 0 }));
    let report = state.clone();
    std::thread::spawn(move || {
        let fetched = fetch(&folder, |at| {
            *report.lock().unwrap() = match at {
                Fetching::Downloading { done, total } => Install::Downloading { done, total },
                Fetching::Unpacking { done, total } => Install::Unpacking { done, total },
            }
        });
        *report.lock().unwrap() = match fetched {
            Ok(()) => Install::Installed,
            Err(e) => {
                eprintln!("music-player: the banks: {e}");
                Install::Failed(e)
            }
        };
    });
    state
}
