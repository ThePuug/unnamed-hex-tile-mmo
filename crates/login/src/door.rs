//! The login service's door: whether players may ask to join at all. With
//! it shut Google turns every ask away itself: the function does not run,
//! and nothing is charged. With it open an ask is paid for whoever makes
//! it, so it need stand open only while players are wanted. A player
//! already in the world stays in it either way.
//!
//! It is open where anyone at all is among those Google lets call the
//! service: a client gives Google no name, so nothing less lets one in.
//! How it stands is found by asking as a client does. It is worked with
//! the `gcloud` on this machine, as an account of its own and never as
//! whoever is signed in there, whose session Google ends within a day. The
//! account's key is in `gcloud`'s own store and nowhere here, and a machine
//! without it can only look. Everything here blocks.

use std::{
    process::{Command, Stdio},
    sync::mpsc,
    thread::{self, sleep},
    time::{Duration, Instant},
};

use ureq::http::StatusCode;

use crate::service::{agent, JOIN};

/// The service [`JOIN`] is, as `gcloud` is told of it.
const SERVICE: [&str; 3] = ["join", "--region=europe-west1", "--project=yasno-games"];

/// Whom `gcloud` works the door as: an account that may say who calls the
/// service, and nothing else.
const ACCOUNT: &str = "--account=svc-yasno-internal@yasno-games.iam.gserviceaccount.com";

/// What the door is: that anyone may call the service.
const ANYONE: [&str; 2] = ["--member=allUsers", "--role=roles/run.invoker"];

/// How long one look waits on an answer.
const LOOK_TIMEOUT: Duration = Duration::from_secs(10);

/// Google's machines hear of a change one after another, and each answers
/// by what it has heard: the change holds once this many looks in a row,
/// this far apart, find it.
const STEADY: u32 = 5;
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// How long a change is waited on: longer than the two minutes Google
/// says one takes as a rule.
const HOLDS_WITHIN: Duration = Duration::from_secs(180);

/// How long `gcloud` has to do one thing, which takes it seconds.
const GCLOUD_WITHIN: Duration = Duration::from_secs(60);

/// Whether an answer from the service is Google turning the ask away at
/// the door: the function gives no such status.
pub(crate) fn turned_away(status: StatusCode) -> bool {
    status == StatusCode::FORBIDDEN
}

/// Whether anyone may ask to join.
pub fn is_open() -> Result<bool, String> {
    // The function refuses a GET before it does anything
    agent(LOOK_TIMEOUT).get(JOIN).call().map(|answer| !turned_away(answer.status())).map_err(|e| format!("the login service cannot be reached: {e}"))
}

/// Opens the door or shuts it, and returns once that holds, or with why it
/// does not. An opening that does not hold in time is taken back.
pub fn set_open(open: bool) -> Result<(), String> {
    // To take out what is not there is an error to gcloud
    if is_open()? == open {
        return Ok(());
    }
    work(open, let_anyone, |open| holds(open, LOOK_EVERY, HOLDS_WITHIN, is_open))
}

/// Has `change` make the door `open` and waits on it by `held`. What fails
/// is left on the side of shut: an opening is undone, or it would come to
/// hold later with no one watching, and a shutting stands.
fn work(open: bool, mut change: impl FnMut(bool) -> Result<(), String>, held: impl FnOnce(bool) -> bool) -> Result<(), String> {
    change(open)?;
    if held(open) {
        return Ok(());
    }
    if !open {
        return Err("shut, but Google still lets some through: CHECK it again in a while".to_owned());
    }
    match change(false) {
        Ok(()) => Err("it did not open in time, and is being shut again".to_owned()),
        Err(why) => Err(format!("it did not open in time and may yet, as it could not be shut: {why}")),
    }
}

/// Whether `look` comes to find the door `open`, [`STEADY`] times in a row
/// and `every` so often, before `within` is out. A look that fails finds
/// nothing.
fn holds(open: bool, every: Duration, within: Duration, mut look: impl FnMut() -> Result<bool, String>) -> bool {
    let since = Instant::now();
    let mut found = 0;
    while since.elapsed() < within {
        found = if look() == Ok(open) { found + 1 } else { 0 };
        if found == STEADY {
            return true;
        }
        sleep(every);
    }
    false
}

/// Has `gcloud` let anyone call the service, or no longer.
fn let_anyone(call: bool) -> Result<(), String> {
    // On Windows it is a script, which is found only by its whole name
    let mut gcloud = Command::new(if cfg!(windows) { "gcloud.cmd" } else { "gcloud" });
    gcloud
        .args(["run", "services", if call { "add-iam-policy-binding" } else { "remove-iam-policy-binding" }])
        .args(SERVICE)
        .args(ANYONE)
        .args([ACCOUNT, "--quiet"])
        .stdin(Stdio::null());
    // Waited on from here and not killed: on Windows that ends the script
    // and leaves what it runs
    let (tell, done) = mpsc::channel();
    thread::spawn(move || tell.send(gcloud.output()));
    let output = done.recv_timeout(GCLOUD_WITHIN).map_err(|_| "gcloud does not answer".to_owned())?;
    let output = output.map_err(|e| format!("gcloud cannot be run: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(refusal(&String::from_utf8_lossy(&output.stderr)))
}

/// Why `gcloud` did not do it: the first line of what it said that is an
/// error, or all there is.
fn refusal(said: &str) -> String {
    let line = said.lines().find(|line| line.starts_with("ERROR:")).or_else(|| said.lines().find(|line| !line.trim().is_empty()));
    line.unwrap_or("gcloud failed and did not say why").trim().to_owned()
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

    /// One machine that has not heard, or one look that fails, starts the
    /// count over.
    #[test]
    fn a_change_holds_once_nothing_answers_by_the_old() {
        let steady = STEADY as usize;
        let mut answers = [vec![Ok(true); steady - 1], vec![Ok(false)], vec![Ok(true); steady - 1], vec![Err("gone".to_owned())], vec![Ok(true); steady]].concat().into_iter();
        assert!(holds(true, Duration::ZERO, Duration::from_secs(60), || answers.next().expect("it looks no further")));
        assert_eq!(answers.next(), None, "and no sooner");
        assert!(!holds(true, Duration::from_millis(1), Duration::from_millis(20), || Ok(false)));
    }

    /// Whatever fails, the door is left shut or on its way to it.
    #[test]
    fn an_opening_that_does_not_hold_is_undone_and_a_shutting_is_not() {
        let worked = |open, held| {
            let mut asked = Vec::new();
            let done = work(open, |open| { asked.push(open); Ok(()) }, |_| held);
            (done.is_ok(), asked)
        };
        assert_eq!(worked(true, true), (true, vec![true]));
        assert_eq!(worked(true, false), (false, vec![true, false]));
        assert_eq!(worked(false, true), (true, vec![false]));
        assert_eq!(worked(false, false), (false, vec![false]));
        assert_eq!(work(true, |_| Err("no key".to_owned()), |_| panic!("nothing to wait on")), Err("no key".to_owned()));
    }

    /// On the live service: finds the door and leaves it as it stands.
    #[test]
    #[ignore = "asks the live service"]
    fn the_door_is_found() {
        is_open().unwrap();
    }

    /// On the live service, with the account's key in `gcloud`: works the
    /// door both ways and leaves it as it stood. Players are let in, or
    /// shut out, for as long as it takes.
    #[test]
    #[ignore = "works the live service's door, with the account's key in gcloud"]
    fn the_door_is_worked() {
        let stood = is_open().unwrap();
        let worked = set_open(!stood).and_then(|()| is_open());
        let back = set_open(stood).and_then(|()| is_open());
        assert_eq!((worked, back), (Ok(!stood), Ok(stood)));
    }
}
