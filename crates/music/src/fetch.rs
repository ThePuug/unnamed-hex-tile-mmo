//! The sampled banks, fetched from their release: a program ships
//! GeneralUser GS alone, and the banks' archive, half a gigabyte and three
//! times that unpacked, comes from GitHub into the folder every program of
//! the studio's reads them from.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::banks::{self, RELEASE, RELEASE_SHA256};

/// What a fetch is doing, and how far it has come of how much, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fetching {
    Downloading { done: u64, total: u64 },
    Unpacking { done: u64, total: u64 },
}

/// The file in a fetched folder that names the release it holds.
const HELD: &str = "release";

/// Whether `folder` holds `RELEASE`, whole, as `fetch` puts it there. Banks
/// unpacked by hand say nothing of their release and are not held.
pub fn held(folder: &Path) -> bool {
    fs::read_to_string(folder.join(HELD)).is_ok_and(|r| r == RELEASE)
}

/// Downloads `RELEASE`'s archive beside `folder`, refuses it unless it
/// hashes to `RELEASE_SHA256`, unpacks it into `folder` in place of what
/// was there, and lets the archive go. One cut short leaves what came of
/// the archive, and the next goes on from there.
pub fn fetch(folder: &Path, progress: impl Fn(Fetching)) -> Result<(), String> {
    let archive = folder.with_file_name(format!("{RELEASE}.7z"));
    let partial = folder.with_file_name(format!("{RELEASE}.7z.partial"));
    let io = |e: io::Error| format!("{}: {e}", partial.display());
    fs::create_dir_all(folder.parent().unwrap_or(folder)).map_err(io)?;

    download(&banks::release_url(), &partial, RELEASE_SHA256, |done, total| progress(Fetching::Downloading { done, total }))?;
    fs::rename(&partial, &archive).map_err(io)?;
    let unpacked = banks::install(&archive, folder, |done, total| progress(Fetching::Unpacking { done, total }));
    let _ = fs::remove_file(&archive);
    unpacked?;
    fs::write(folder.join(HELD), RELEASE).map_err(|e| format!("{}: {e}", folder.display()))
}

/// Downloads `url` into `partial`, on from what is there of it already, and
/// refuses it, leaving nothing, unless the whole hashes to `sha256`.
fn download(url: &str, partial: &Path, sha256: &str, progress: impl Fn(u64, u64)) -> Result<(), String> {
    let io = |e: io::Error| format!("{}: {e}", partial.display());
    let net = |e: &dyn std::fmt::Display| format!("{url}: {e}");
    let mut hash = Sha256::new();
    let mut have = match File::open(partial) {
        Ok(mut f) => io::copy(&mut f, &mut hash).map_err(io)?,
        Err(_) => 0,
    };

    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(20))).timeout_recv_response(Some(Duration::from_secs(30))).build().into();
    let ask = agent.get(url);
    let response = if have > 0 { ask.header("Range", format!("bytes={have}-")) } else { ask }.call();
    match response {
        // Nothing is left to send of a file that is all there.
        Err(ureq::Error::StatusCode(416)) => {}
        Err(e) => return Err(net(&e)),
        Ok(response) => {
            // A server that sends the whole of it again begins it again.
            if response.status() != 206 {
                hash = Sha256::new();
                have = 0;
            }
            let total = have + response.body().content_length().unwrap_or(0);
            let file = OpenOptions::new().create(true).write(true).append(have > 0).truncate(have == 0).open(partial).map_err(io)?;
            let mut out = BufWriter::new(file);
            let mut body = response.into_body().into_reader();
            let mut buf = vec![0u8; 1 << 18];
            loop {
                progress(have, total);
                let n = body.read(&mut buf).map_err(|e| net(&e))?;
                if n == 0 {
                    break;
                }
                hash.update(&buf[..n]);
                out.write_all(&buf[..n]).map_err(io)?;
                have += n as u64;
            }
            out.flush().map_err(io)?;
            if have < total {
                return Err(net(&"the connection closed early"));
            }
        }
    }

    let digest = format!("{:x}", hash.finalize());
    if digest != sha256 {
        let _ = fs::remove_file(partial);
        return Err(format!("{url} hashes to {digest}, not {sha256}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::mpsc;

    fn scratch(name: &str) -> PathBuf {
        let at = std::env::temp_dir().join(format!("music-fetch-{name}-{}", std::process::id()));
        let _ = fs::remove_file(&at);
        at
    }

    fn hashed(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    /// Serves `file` once, from where it is asked to, and hangs up after
    /// `send` bytes; the byte it was asked from arrives on the channel.
    fn serve(file: Vec<u8>, send: usize) -> (String, mpsc::Receiver<usize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/banks.7z", listener.local_addr().unwrap());
        let (tell, asked) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut from = 0;
            for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                let line = line.unwrap().to_lowercase();
                if let Some(range) = line.strip_prefix("range: bytes=") {
                    from = range.trim_end_matches('-').parse().unwrap();
                }
                if line.is_empty() {
                    break;
                }
            }
            let _ = tell.send(from);
            let left = &file[from..];
            let status = if from > 0 { "206 Partial Content" } else { "200 OK" };
            write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n", left.len()).unwrap();
            stream.write_all(&left[..send.min(left.len())]).unwrap();
        });
        (url, asked)
    }

    #[test]
    fn a_download_cut_short_goes_on_from_where_it_was() {
        let file: Vec<u8> = (0..900_000u32).map(|i| (i % 251) as u8).collect();
        let partial = scratch("resumed");

        let (url, _) = serve(file.clone(), 500_000);
        download(&url, &partial, &hashed(&file), |_, _| {}).unwrap_err();
        let came = fs::metadata(&partial).unwrap().len() as usize;
        assert!(came > 0 && came < file.len(), "{came} came");

        let (url, asked) = serve(file.clone(), usize::MAX);
        download(&url, &partial, &hashed(&file), |_, _| {}).unwrap();
        assert_eq!(asked.recv().unwrap(), came);
        assert_eq!(fs::read(&partial).unwrap(), file);
        let _ = fs::remove_file(&partial);
    }

    #[test]
    fn a_file_that_is_not_the_release_is_refused_and_not_kept() {
        let partial = scratch("refused");
        let (url, _) = serve(b"another".to_vec(), usize::MAX);
        let e = download(&url, &partial, &hashed(b"the release"), |_, _| {}).unwrap_err();
        assert!(e.contains("hashes to"), "{e}");
        assert!(!partial.exists());
    }
}
