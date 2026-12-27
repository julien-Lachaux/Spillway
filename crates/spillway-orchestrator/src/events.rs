//! The events the client polls to compute its notifications: one append-only file, written when a
//! task changes in a way someone may want to know.

use std::fs::OpenOptions;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::task::{State, Task, WaitingReason};

const FILE: &str = "events.jsonl";
/// The answer of `event.list`.
const MAX_LISTED: usize = 1000;
const MAX_READ_BYTES: u64 = 64 << 20;
/// Once this many are written, the older half goes: a client reads them from the first one, up to
/// a limit of its own (20,000), and would never see the new ones after it.
const MAX_KEPT: usize = 10_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub seq: u64,
    pub at: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub task: String,
    pub project: String,
    pub environment: String,
}

/// What the change of a task from `before` to `after` is worth telling, if anything.
pub fn kind(before: &Task, after: &Task) -> Option<&'static str> {
    let now_waits =
        |r| after.waiting_reason == Some(r) && before.waiting_reason != after.waiting_reason;
    match after.state {
        State::Done if before.state != State::Done => Some("task.done"),
        State::Failed if before.state != State::Failed => Some("task.failed"),
        _ if now_waits(WaitingReason::Publication) => Some("task.review_waiting"),
        _ if now_waits(WaitingReason::EnvironmentUnreachable) => Some("environment.unreachable"),
        _ => None,
    }
}

/// Events after `after`, oldest first.
pub fn list(root: &Path, after: u64) -> io::Result<Vec<Event>> {
    Ok(all(root)?
        .into_iter()
        .filter(|e| e.seq > after)
        .take(MAX_LISTED)
        .collect())
}

fn all(root: &Path) -> io::Result<Vec<Event>> {
    let mut file = match std::fs::File::open(root.join(FILE)) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    // The newest ones, of a file an earlier version let grow.
    let size = file.metadata()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(MAX_READ_BYTES)))?;
    // A line cut there, or by an interrupted write, is left out.
    BufReader::new(file.take(MAX_READ_BYTES))
        .split(b'\n')
        .filter_map(|line| line.map(|l| serde_json::from_slice(&l).ok()).transpose())
        .collect()
}

/// Only `serve` writes, one change at a time.
pub fn append(root: &Path, at: String, kind: &str, task: &Task) -> io::Result<()> {
    let mut events = all(root)?;
    if events.len() >= MAX_KEPT {
        events.drain(..events.len() - MAX_KEPT / 2);
        rewrite(root, &events)?;
    }
    let event = Event {
        seq: events.last().map_or(1, |e| e.seq + 1),
        at,
        kind: kind.into(),
        task: task.id.clone(),
        project: task.project.clone(),
        environment: task.environment.clone(),
    };
    let mut file = private().read(true).append(true).open(root.join(FILE))?;
    let mut line = Vec::new();
    if cut(&mut file)? {
        line.push(b'\n');
    }
    serde_json::to_writer(&mut line, &event)?;
    line.push(b'\n');
    file.write_all(&line)
}

fn private() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// Whole or not at all: a client may be reading.
fn rewrite(root: &Path, events: &[Event]) -> io::Result<()> {
    let tmp = root.join(format!("{FILE}.tmp"));
    let mut text = Vec::new();
    for event in events {
        serde_json::to_writer(&mut text, event)?;
        text.push(b'\n');
    }
    // A leftover of an interrupted write.
    let _ = std::fs::remove_file(&tmp);
    let mut file = private().write(true).open(&tmp)?;
    file.write_all(&text)?;
    file.sync_all()?;
    std::fs::rename(&tmp, root.join(FILE))
}

/// Whether the last write was interrupted: the next event would be lost with what is left of it.
fn cut(file: &mut std::fs::File) -> io::Result<bool> {
    if file.seek(SeekFrom::End(0))? == 0 {
        return Ok(false);
    }
    file.seek(SeekFrom::End(-1))?;
    let mut last = [0];
    file.read_exact(&mut last)?;
    Ok(last != *b"\n")
}
