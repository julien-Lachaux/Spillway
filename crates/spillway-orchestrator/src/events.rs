//! The events the client polls to compute its notifications: one append-only file, written when a
//! task changes in a way someone may want to know.

use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::task::{State, Task, WaitingReason};

const FILE: &str = "events.jsonl";
/// The older ones. Nothing reads it back.
const ARCHIVE: &str = "events.old.jsonl";
/// The answer of `event.list`.
const MAX_LISTED: usize = 1000;
const MAX_READ_BYTES: u64 = 64 << 20;
/// Enough for the last whole line.
const ARCHIVE_TAIL_BYTES: u64 = 64 << 10;
/// Once this many are there, the older half moves to the archive: a client reads them from the
/// first one, up to a limit of its own (20,000), and would never see the new ones after it.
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
    Ok(read(&root.join(FILE), MAX_READ_BYTES)?
        .into_iter()
        .map(|(_, e)| e)
        .filter(|e| e.seq > after)
        .take(MAX_LISTED)
        .collect())
}

/// The events in the last `max` bytes of a file, each with where its line starts.
fn read(path: &Path, max: u64) -> io::Result<Vec<(u64, Event)>> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut start = file.metadata()?.len().saturating_sub(max);
    file.seek(SeekFrom::Start(start))?;
    let mut found = Vec::new();
    for line in BufReader::new(file.take(max)).split(b'\n') {
        let line = line?;
        // A line cut there, or by an interrupted write, is left out.
        if let Ok(event) = serde_json::from_slice(&line) {
            found.push((start, event));
        }
        start += line.len() as u64 + 1;
    }
    Ok(found)
}

/// Only `serve` writes, one change at a time.
pub fn append(root: &Path, at: String, kind: &str, task: &Task) -> io::Result<()> {
    let events = read(&root.join(FILE), MAX_READ_BYTES)?;
    let last = match events.last() {
        Some((_, last)) => last.seq,
        None => last_archived(root)?,
    };
    let event = Event {
        seq: last + 1,
        at,
        kind: kind.into(),
        task: task.id.clone(),
        project: task.project.clone(),
        environment: task.environment.clone(),
    };
    if events.len() >= MAX_KEPT {
        // Tried again at the next event: this one is not lost for it.
        if let Err(e) = archive(root, events[events.len() - MAX_KEPT / 2].0) {
            eprintln!("spillway-orchestrator: cannot archive the older events: {e}");
        }
    }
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

/// The number of the last event of the archive, 0 without one.
fn last_archived(root: &Path) -> io::Result<u64> {
    let tail = read(&root.join(ARCHIVE), ARCHIVE_TAIL_BYTES)?;
    Ok(tail.last().map_or(0, |(_, e)| e.seq))
}

/// Move what comes before `from` to the archive. Interrupted anywhere, the next one goes on from
/// the last event that is whole in the archive: none is lost, none is there twice.
fn archive(root: &Path, from: u64) -> io::Result<()> {
    let done = last_archived(root)?;
    let mut old = private().read(true).append(true).open(root.join(ARCHIVE))?;
    if cut(&mut old)? {
        old.write_all(b"\n")?;
    }
    let mut old = BufWriter::new(old);
    let mut file = BufReader::new(File::open(root.join(FILE))?);
    let mut before = (&mut file).take(from);
    let mut line = Vec::new();
    let mut missing = false;
    while before.read_until(b'\n', &mut line)? > 0 {
        missing = missing || serde_json::from_slice::<Event>(&line).is_ok_and(|e| e.seq > done);
        if missing {
            old.write_all(&line)?;
        }
        line.clear();
    }
    old.into_inner()?.sync_all()?;
    // Replaced at once: a client may be reading.
    let tmp = root.join(format!("{FILE}.tmp"));
    // A leftover of an interrupted write.
    let _ = std::fs::remove_file(&tmp);
    let mut kept = private().write(true).open(&tmp)?;
    io::copy(&mut file, &mut kept)?;
    kept.sync_all()?;
    std::fs::rename(&tmp, root.join(FILE))
}

/// Whether the last write was interrupted: the next event would be lost with what is left of it.
fn cut(file: &mut File) -> io::Result<bool> {
    if file.seek(SeekFrom::End(0))? == 0 {
        return Ok(false);
    }
    file.seek(SeekFrom::End(-1))?;
    let mut last = [0];
    file.read_exact(&mut last)?;
    Ok(last != *b"\n")
}
