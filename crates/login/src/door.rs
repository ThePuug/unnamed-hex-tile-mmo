//! The login service's door: whether players may ask to join at all. With
//! it shut Google turns every ask away itself: the function does not run,
//! and nothing is charged. With it open an ask is paid for whoever makes
//! it, so it need stand open only while players are wanted. A player
//! already in the world stays in it either way.
//!
//! The door is worked with the `gcloud` on this machine, as whoever is
//! signed in to it: no key to the service is kept here. Each call blocks
//! for a few seconds.

use std::process::{Command, Stdio};

/// What `gcloud` is told of where the function `service::join` asks is.
const SERVICE: [&str; 3] = ["join", "--region=europe-west1", "--project=yasno-games"];

/// What the service's description says where anyone may ask.
const ANYONE: &str = "metadata.annotations[\"run.googleapis.com/invoker-iam-disabled\"]";

fn gcloud(verb: &str, more: &[&str]) -> Result<String, String> {
    // On Windows it is a script, which is found only by its whole name
    let program = if cfg!(windows) { "gcloud.cmd" } else { "gcloud" };
    let output = Command::new(program)
        .args(["run", "services", verb])
        .args(SERVICE)
        .args(more)
        .arg("--quiet")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("gcloud cannot be run: {e}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned());
    }
    Err(refusal(&String::from_utf8_lossy(&output.stderr)))
}

/// Why `gcloud` did not do it: the first line of what it said that is an
/// error, or all there is.
fn refusal(said: &str) -> String {
    let line = said.lines().find(|line| line.starts_with("ERROR:")).or_else(|| said.lines().find(|line| !line.trim().is_empty()));
    line.unwrap_or("gcloud failed and did not say why").trim().to_owned()
}

/// Whether anyone may ask to join.
pub fn is_open() -> Result<bool, String> {
    gcloud("describe", &[&format!("--format=value({ANYONE})")]).map(|said| said.eq_ignore_ascii_case("true"))
}

/// Opens the door or shuts it, which holds as this returns.
pub fn set_open(open: bool) -> Result<(), String> {
    gcloud("update", &[if open { "--no-invoker-iam-check" } else { "--invoker-iam-check" }]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn why_it_was_not_done_is_the_error_and_not_what_came_before_it() {
        assert_eq!(refusal("Updating...\nERROR: (gcloud.run) no rights\n  more of it\n"), "ERROR: (gcloud.run) no rights");
        assert_eq!(refusal("\nnot signed in\n"), "not signed in");
        assert_eq!(refusal(""), "gcloud failed and did not say why");
    }

    /// On the live service, as whoever is signed in to `gcloud`: reads the
    /// door and leaves it as it stands.
    #[test]
    #[ignore = "asks the live service, with gcloud signed in"]
    fn the_door_is_read() {
        is_open().unwrap();
    }
}
