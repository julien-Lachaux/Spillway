//! The journals of the other environments, read over SSH with `journal.export`. Which ones is
//! said by `--env` and by `environments.toml`, a file of the workstation only: unlike
//! `routing.toml` it is never copied to an environment.
//!
//! What an environment answers is written by agents: it is bounded in size and time, and every
//! event is validated again here.

use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use spillway_common::envelope::{ErrorCode, Reply};
use spillway_common::request::{Actor, Request};
use spillway_log::event::Event;
use spillway_log::{fields, journal};
use spillway_routing::{default_path, plain};

const LIST_FILE: &str = "environments.toml";
const MAX_LIST_BYTES: u64 = 64 * 1024;
const MAX_DESTINATIONS: usize = 32;
const MAX_DESTINATION_CHARS: usize = 255;
/// One answer. Eight weeks of a busy environment are a few megabytes.
const MAX_ANSWER_BYTES: u64 = 16 * 1024 * 1024;
/// The whole call, connection included.
const TIME_LIMIT: Duration = Duration::from_secs(60);
/// Debug builds only, for the tests: a shorter time limit, in milliseconds.
const TIME_LIMIT_SEAM: &str = "SPILLWAY_TEST_SSH_LIMIT_MS";
const MAX_ERROR_CHARS: usize = 200;

/// What happened with one environment, as the report says it.
#[derive(Debug, Serialize)]
pub struct Collected {
    pub destination: String,
    /// `false`: its attempts are missing from the report, which is not the same as none.
    pub collected: bool,
    /// Events accepted.
    pub events: usize,
    /// Lines the environment could not read, and events refused here.
    pub skipped_lines: usize,
    pub error: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    #[serde(default)]
    environments: Vec<String>,
}

/// An argument of `ssh` that cannot be taken for an option or for two words.
fn check(destination: &str) -> Result<(), String> {
    let bad = destination.is_empty()
        || destination.starts_with('-')
        || destination.chars().count() > MAX_DESTINATION_CHARS
        || destination
            .chars()
            .any(|c| c.is_whitespace() || fields::is_unsafe_char(c));
    if bad {
        let shown: String = destination.chars().take(40).collect();
        return Err(format!(
            "refused SSH destination '{}': it must not be empty, start with '-' or hold a space",
            plain(&shown)
        ));
    }
    Ok(())
}

/// The list of `path`; a missing file is an empty list.
fn listed(path: &Path) -> Result<Vec<String>, String> {
    let shown = plain(&path.display().to_string());
    let cannot = |e: io::Error| format!("cannot read {shown}: {e}");
    // Checked before opening: opening a named pipe would block.
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(cannot(e)),
    };
    if !meta.is_file() || meta.len() > MAX_LIST_BYTES {
        return Err(format!("{shown} is not a file of a reasonable size"));
    }
    #[cfg(unix)]
    if std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o077 != 0 {
        return Err(format!(
            "{shown} is open to other accounts: run 'chmod 600' on it"
        ));
    }
    let text = fs::read_to_string(path).map_err(cannot)?;
    // The parser's message only, not the source line.
    toml::from_str::<List>(&text)
        .map(|list| list.environments)
        .map_err(|e| format!("{shown} is refused: {}", plain(e.message())))
}

/// The destinations of `--env`, then of the list file when `with_list`, each once.
pub fn destinations(given: &[String], with_list: bool) -> Result<Vec<String>, String> {
    let mut all = given.to_vec();
    if with_list {
        // Without a configuration folder there is no list.
        if let Ok(matrix) = default_path(&|name| std::env::var_os(name)) {
            all.extend(listed(&matrix.with_file_name(LIST_FILE))?);
        }
    }
    let mut once = Vec::new();
    for destination in all {
        check(&destination)?;
        if !once.contains(&destination) {
            once.push(destination);
        }
    }
    if once.len() > MAX_DESTINATIONS {
        return Err(format!("at most {MAX_DESTINATIONS} environments"));
    }
    Ok(once)
}

/// Ask every destination at the same time; the answers are in the order of the destinations.
pub fn collect(
    destinations: &[String],
    since: jiff::Timestamp,
) -> Vec<(Collected, Option<journal::Content>)> {
    let request = Request {
        command: "journal.export".into(),
        actor: Actor::Operator,
        args: Map::from_iter([(
            "since".into(),
            json!(since.strftime("%Y-%m-%d").to_string()),
        )]),
    }
    .to_json();
    let limit = time_limit();
    thread::scope(|scope| {
        let calls: Vec<_> = destinations
            .iter()
            .map(|destination| {
                let request = &request;
                (
                    destination,
                    scope.spawn(move || ask(destination, request, limit)),
                )
            })
            .collect();
        calls
            .into_iter()
            .map(|(destination, call)| {
                let answer = call
                    .join()
                    .unwrap_or_else(|_| Err("internal error".to_string()));
                let mut collected = Collected {
                    destination: destination.clone(),
                    collected: answer.is_ok(),
                    events: 0,
                    skipped_lines: 0,
                    error: None,
                };
                match answer {
                    Ok((content, unreadable)) => {
                        collected.events = content.events.len();
                        collected.skipped_lines = unreadable.saturating_add(content.skipped.len());
                        (collected, Some(content))
                    }
                    Err(why) => {
                        collected.error = Some(why);
                        (collected, None)
                    }
                }
            })
            .collect()
    })
}

fn time_limit() -> Duration {
    cfg!(debug_assertions)
        .then(|| std::env::var(TIME_LIMIT_SEAM).ok()?.parse().ok())
        .flatten()
        .map_or(TIME_LIMIT, Duration::from_millis)
}

/// Read at most `max` bytes on a thread, which is never waited for: a process started by `ssh`
/// may keep the pipe open after `ssh` is killed.
fn reader(pipe: impl Read + Send + 'static, max: u64) -> Receiver<io::Result<Vec<u8>>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut limited = pipe.take(max);
        let read = limited.read_to_end(&mut bytes);
        let full = bytes.len() as u64 >= max;
        let _ = sender.send(read.map(|_| bytes));
        // A process that writes more than is kept must not block on a full pipe.
        if !full {
            return;
        }
        let _ = io::copy(&mut limited.into_inner(), &mut io::sink());
    });
    receiver
}

fn wait(child: &mut Child, deadline: Instant) -> Option<ExitStatus> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            _ => return None,
        }
    }
}

/// The events of one environment and how many lines it could not read.
fn ask(
    destination: &str,
    request: &str,
    limit: Duration,
) -> Result<(journal::Content, usize), String> {
    let mut child = Command::new("ssh")
        .args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=15", "--"])
        .args([destination, "spillway-env", "rpc"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start ssh: {e}"))?;
    let deadline = Instant::now() + limit;
    let (Some(mut stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Err("cannot talk to ssh".into());
    };
    // Far smaller than a pipe holds. If ssh already stopped, its status says why.
    let _ = stdin.write_all(request.as_bytes());
    drop(stdin);
    let output = reader(stdout, MAX_ANSWER_BYTES + 1);
    let errors = reader(stderr, 4096);
    let answer = output.recv_timeout(limit);
    let too_large = matches!(&answer, Ok(Ok(b)) if b.len() as u64 > MAX_ANSWER_BYTES);
    let status = match (&answer, too_large) {
        (Ok(Ok(_)), false) => wait(&mut child, deadline),
        _ => None,
    };
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    if too_large {
        return Err(format!(
            "the answer is larger than {MAX_ANSWER_BYTES} bytes"
        ));
    }
    let (Ok(Ok(bytes)), Some(status)) = (answer, status) else {
        return Err(format!("no answer within {} s", limit.as_secs()));
    };
    let reply = std::str::from_utf8(&bytes)
        .ok()
        .and_then(|text| text.lines().rev().find(|l| !l.trim().is_empty()))
        .and_then(Reply::parse_line);
    match reply {
        Some(Reply::Success(data)) if status.success() => events(data),
        Some(Reply::Failure(error)) if error.code == ErrorCode::UnknownCommand => {
            Err("its spillway-env has no 'journal export': update it".into())
        }
        Some(Reply::Failure(error)) => Err(short(&format!("{}: {}", error.code, error.message))),
        _ => {
            let said = errors
                .recv_timeout(Duration::from_secs(1))
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default();
            let said = String::from_utf8_lossy(&said);
            let last = said.lines().rev().find(|l| !l.trim().is_empty());
            let status = status
                .code()
                .map_or_else(|| "a signal".into(), |code| format!("status {code}"));
            Err(short(&format!(
                "ssh ended with {status} and no result: {}",
                last.unwrap_or("no message")
            )))
        }
    }
}

/// Text from the other side: one clean line, cut short.
fn short(text: &str) -> String {
    plain(&text.chars().take(MAX_ERROR_CHARS).collect::<String>())
}

/// Every event is read as a journal line is: same format, same rules.
fn events(mut data: Value) -> Result<(journal::Content, usize), String> {
    let unreadable = data["skipped"].as_u64();
    // `get_mut`, not an index: indexing anything but an object for writing panics.
    let list = data.get_mut("events").map(Value::take);
    let (Some(Value::Array(list)), Some(unreadable)) = (list, unreadable) else {
        return Err("the answer is not a journal export".into());
    };
    let mut content = journal::Content::default();
    for (index, value) in list.into_iter().enumerate() {
        match Event::from_line(value.to_string().as_bytes()) {
            Ok(event) => content.events.push((index + 1, event)),
            Err(why) => content.skipped.push((index + 1, why)),
        }
    }
    Ok((content, usize::try_from(unreadable).unwrap_or(usize::MAX)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_destination_cannot_be_an_option_or_two_words() {
        for good in [
            "dev-server-1",
            "agent@dev-server-1.example.com",
            "ssh://a@b:22",
        ] {
            assert!(check(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "-oProxyCommand=id",
            "-v",
            "a b",
            "a\tb",
            "a\nb",
            "a\u{1b}b",
            &"a".repeat(256),
        ] {
            assert!(check(bad).is_err(), "{bad:?}");
        }
        assert!(destinations(&["a".into(), "a".into()], false).unwrap() == ["a"]);
    }

    #[test]
    fn every_event_of_an_answer_is_validated() {
        let good = json!({"v":1,"event":"review","id":"a","at":"2026-12-22T10:00:00Z",
                          "verdict":"accepted","reviewer":"operator"});
        let mut bad = good.clone();
        bad["id"] = json!("a b");
        let (content, unreadable) =
            events(json!({"events": [good, bad, 3], "skipped": 2})).unwrap();
        assert_eq!((content.events.len(), content.skipped.len()), (1, 2));
        assert_eq!(unreadable, 2);
        for wrong in [
            json!({}),
            json!({"events": []}),
            json!({"events": {}, "skipped": 0}),
            json!([]),
            json!("events"),
            json!(7),
        ] {
            assert!(events(wrong).is_err());
        }
    }
}
