//! `run.list` and `run.output`: the runs of this runner, read from the state the run queue
//! (`runq`) keeps in `SPILLWAY_RUNQ_HOME`. Read-only (class R): the queue lock is not taken and nothing is
//! created, repaired or changed.
//!
//! Everything read here was written by, or next to, the code of the projects: an unreadable
//! ticket or line is left out, and the output of a run is handed over as plain text.

use std::collections::HashSet;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::Timestamp;
use serde::Serialize;
use serde_json::{json, Map, Value};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::Role;
use spillway_common::request::Request;
use spillway_engine::clean_text;

use crate::machine::{open_untrusted, read_untrusted, Machine};
use crate::settings::Settings;

const DEFAULT_LIMIT: u64 = 50;
const MAX_LIMIT: u64 = 500;
const DEFAULT_TAIL: u64 = 200;
const MAX_TAIL: u64 = 5000;
const MAX_TICKET_BYTES: u64 = 16 * 1024;
/// The end of the history that is read: tens of thousands of runs.
const MAX_HISTORY_BYTES: u64 = 4 * 1024 * 1024;
/// The end of a log that is read, so that an answer stays below what a client accepts.
const MAX_OUTPUT_BYTES: u64 = 2 * 1024 * 1024;
const MAX_TEXT_CHARS: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Waiting,
    Running,
    Done,
    Failed,
    Cancelled,
    Timeout,
    Disconnected,
}

impl State {
    fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Timeout => "timeout",
            Self::Disconnected => "disconnected",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Run {
    id: String,
    project: String,
    /// `None`: run by a `runq` that did not record it.
    commit: Option<String>,
    /// The label given by the client; empty when it gave none.
    task: String,
    state: State,
    exit_code: Option<i64>,
    started_at: Option<String>,
    finished_at: Option<String>,
    /// As the queue knows it: the environment that sent the run, its address when its key has no
    /// name, or `local`.
    source: String,
}

/// What follows `run list` or `run output` on the command line.
pub fn from_cli(command: &str, rest: &[&str]) -> Result<Map<String, Value>, String> {
    let (mut names, options): (&[&str], &[&str]) = match command {
        "run.list" => (&[], &["project", "limit"]),
        _ => (&["id"], &["tail"]),
    };
    let mut args = Map::new();
    let mut words = rest.iter();
    while let Some(word) = words.next() {
        let (name, value) = if let Some(option) = word.strip_prefix("--") {
            let name = options
                .iter()
                .find(|o| **o == option)
                .ok_or_else(|| format!("unknown option {word:?}"))?;
            let value = words
                .next()
                .ok_or_else(|| format!("{word} needs a value"))?;
            let value = match *name {
                "project" => json!(value),
                _ => json!(value
                    .parse::<u64>()
                    .map_err(|_| format!("{word} needs a number"))?),
            };
            (*name, value)
        } else {
            let (name, others) = names
                .split_first()
                .ok_or_else(|| format!("unexpected argument {word:?}"))?;
            names = others;
            (*name, json!(word))
        };
        if args.insert(name.into(), value).is_some() {
            return Err(format!("{name} is given twice"));
        }
    }
    match names.first() {
        Some(name) => Err(format!("the {name} is missing")),
        None => Ok(args),
    }
}

/// Runs either command; the result as JSON, and as text for people.
pub fn run(
    machine: &Machine,
    settings: &Settings,
    request: &Request,
) -> Result<(Value, String), ContractError> {
    let listing = request.command == "run.list";
    request.allow_args(if listing {
        &["project", "limit"]
    } else {
        &["id", "tail"]
    })?;
    if !settings.may_have_role(Role::Runner) {
        return Err(ContractError::invalid(format!(
            "{} needs the runner role, which this environment does not have",
            request.command
        )));
    }
    let home = machine
        .home
        .as_deref()
        .ok_or_else(|| failed("the home folder cannot be found (HOME)"))?;
    let home = settings.queue(machine, home);
    if settings.declares(Role::Runner) {
        installed(&home)?;
    }
    if listing {
        list(machine, &home, request)
    } else {
        output(machine, &home, request)
    }
}

/// A queue that is not there is not an empty queue.
fn installed(home: &Path) -> Result<(), ContractError> {
    match std::fs::read_dir(home.join("queue/tickets")) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Err(ContractError::new(
            ErrorCode::NotConfigured,
            format!(
                "the run queue is not installed in {}: root must run bootstrap.sh",
                home.display()
            ),
        )),
        Err(e) => Err(failed(format!("cannot read the queue: {e}"))),
    }
}

/// The entry of `environment.check` about the queue of this runner.
pub fn check(machine: &Machine, settings: &Settings) -> Result<String, String> {
    let home = machine
        .home
        .as_deref()
        .ok_or("the home folder cannot be found (HOME)")?;
    let home = settings.queue(machine, home);
    installed(&home).map_err(|e| e.message)?;
    let runs = tickets(machine, &home).map_err(|e| e.message)?;
    Ok(format!("{}: {} in the queue", home.display(), runs.len()))
}

fn list(
    machine: &Machine,
    home: &Path,
    request: &Request,
) -> Result<(Value, String), ContractError> {
    let project = text(request, "project")?;
    if project.is_some_and(|p| !valid_project(p)) {
        return Err(ContractError::invalid("`project` is not a project name"));
    }
    let limit = number(request, "limit", DEFAULT_LIMIT, MAX_LIMIT)?;
    let mut runs = all(machine, home)?;
    runs.retain(|r| project.is_none_or(|p| r.project == p));
    runs.truncate(limit);
    let text = runs.iter().map(line).collect();
    Ok((json!({ "runs": runs }), text))
}

fn output(
    machine: &Machine,
    home: &Path,
    request: &Request,
) -> Result<(Value, String), ContractError> {
    // Checked before it becomes a file name.
    let id = text(request, "id")?
        .filter(|id| is_id(id))
        .ok_or_else(|| ContractError::invalid("`id` must be the id of a run"))?;
    let tail = number(request, "tail", DEFAULT_TAIL, MAX_TAIL)?;
    let log = home.join("logs").join(format!("{id}.log"));
    let (lines, truncated, expired) = match read_end(&log, MAX_OUTPUT_BYTES) {
        Ok((bytes, cut)) => {
            let text = String::from_utf8_lossy(&bytes);
            let lines: Vec<String> = text.lines().map(String::from).collect();
            let skipped = lines.len().saturating_sub(tail);
            (lines[skipped..].to_vec(), cut || skipped > 0, false)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let run = all(machine, home)?
                .into_iter()
                .find(|r| r.id == id)
                .ok_or_else(|| {
                    ContractError::new(ErrorCode::UnknownRun, format!("no run {id} here"))
                        .detail("id", id)
                })?;
            // A run that waits, or has just started, has no log yet.
            let live = matches!(run.state, State::Waiting | State::Running);
            (Vec::new(), false, !live)
        }
        Err(e) => return Err(failed(format!("cannot read the output of {id}: {e}"))),
    };
    let text = if expired {
        "(the log of this run was rotated out)\n".to_string()
    } else {
        lines
            .iter()
            .map(|l| format!("{}\n", clean_text(l, MAX_TEXT_CHARS)))
            .collect()
    };
    let json = json!({ "lines": lines, "truncated": truncated, "expired": expired });
    Ok((json, text))
}

/// Every run known, the last to arrive first: the queue, then the history.
fn all(machine: &Machine, home: &Path) -> Result<Vec<Run>, ContractError> {
    // In this order: a run that ends meanwhile is seen twice rather than never.
    let mut live = tickets(machine, home)?;
    let history = match read_end(&home.join("history.tsv"), MAX_HISTORY_BYTES) {
        Ok((bytes, _)) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(e) => return Err(failed(format!("cannot read the history of the runs: {e}"))),
    };
    let zone = TimeZone::system();
    let mut finished: Vec<Run> = history.lines().filter_map(|l| past(l, &zone)).collect();
    let ended: HashSet<&str> = finished.iter().map(|r| r.id.as_str()).collect();
    live.retain(|r| !ended.contains(r.id.as_str()));
    finished.reverse();
    live.append(&mut finished);
    Ok(live)
}

/// The runs in the queue, the last to arrive first.
fn tickets(machine: &Machine, home: &Path) -> Result<Vec<Run>, ContractError> {
    let unreadable = |e: std::io::Error| failed(format!("cannot read the queue: {e}"));
    let folder = match std::fs::read_dir(home.join("queue/tickets")) {
        Ok(folder) => folder,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(unreadable(e)),
    };
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in folder {
        files.push(entry.map_err(unreadable)?.path());
    }
    // The order of the names is the order of arrival.
    files.sort();
    Ok(files
        .iter()
        .rev()
        .filter_map(|file| read_untrusted(file, MAX_TICKET_BYTES).ok())
        .filter_map(|bytes| present(machine, &String::from_utf8_lossy(&bytes)))
        .collect())
}

/// A ticket. `None` when it is unreadable, or when the process that owns it is gone: the queue
/// drops such a ticket at its next turn.
fn present(machine: &Machine, ticket: &str) -> Option<Run> {
    let get = |key: &str| {
        ticket
            .lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
    };
    let state = match get("state")? {
        "waiting" => State::Waiting,
        "running" => State::Running,
        _ => return None,
    };
    let pid: u32 = get("pid")?.parse().ok()?;
    if start_time(machine, pid)? != get("start")? {
        return None;
    }
    let id = get("job").filter(|id| is_id(id))?;
    let project = get("project").filter(|p| valid_project(p))?;
    Some(Run {
        id: id.into(),
        project: project.into(),
        commit: get("sha").filter(|c| is_commit(c)).map(String::from),
        task: get("label").unwrap_or_default().into(),
        state,
        exit_code: None,
        started_at: get("run_since").and_then(|s| at(s.parse().ok()?)),
        finished_at: None,
        source: get("client").unwrap_or_default().into(),
    })
}

/// Start time of a process, as `runq` records it: field 22 of its `stat`. The name of the
/// process, in parentheses, may hold anything.
fn start_time(machine: &Machine, pid: u32) -> Option<String> {
    let stat = std::fs::read(machine.path(&format!("proc/{pid}/stat"))).ok()?;
    let stat = String::from_utf8_lossy(&stat);
    let (_, fields) = stat.rsplit_once(") ")?;
    fields.split_whitespace().nth(19).map(String::from)
}

/// A line of the history. Its first column is a local time without its offset.
fn past(line: &str, zone: &TimeZone) -> Option<Run> {
    let columns: Vec<&str> = line.split('\t').collect();
    let [queued, id, project, label, client, waited, lasted, code, outcome, ref rest @ ..] =
        columns[..]
    else {
        return None;
    };
    if !is_id(id) || !valid_project(project) {
        return None;
    }
    let exit_code: i64 = code.parse().ok()?;
    let state = match outcome {
        "done" if exit_code == 0 => State::Done,
        "done" => State::Failed,
        "cancelled" => State::Cancelled,
        "timeout" => State::Timeout,
        "disconnected" => State::Disconnected,
        _ => return None,
    };
    let queued = DateTime::strptime("%Y-%m-%d %H:%M:%S", queued).ok()?;
    let queued = zone.to_timestamp(queued).ok()?.as_second();
    let started = queued.checked_add(waited.parse().ok()?)?;
    let finished = started.checked_add(lasted.parse().ok()?)?;
    Some(Run {
        id: id.into(),
        project: project.into(),
        commit: rest
            .first()
            .filter(|c| is_commit(c))
            .map(|c| (*c).to_string()),
        task: label.into(),
        state,
        exit_code: Some(exit_code),
        started_at: Some(at(started)?),
        finished_at: Some(at(finished)?),
        source: client.into(),
    })
}

fn at(seconds: i64) -> Option<String> {
    Some(Timestamp::from_second(seconds).ok()?.to_string())
}

/// The last `max` bytes of a file, from the start of a line, and whether something was left out.
fn read_end(path: &Path, max: u64) -> std::io::Result<(Vec<u8>, bool)> {
    let mut file = open_untrusted(path)?;
    let start = file.metadata()?.len().saturating_sub(max);
    // One byte more: the line starts there when it is a line ending.
    file.seek(SeekFrom::Start(start.saturating_sub(1)))?;
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes)?;
    if start > 0 {
        // A single line longer than that is cut anywhere.
        let line = bytes.iter().position(|b| *b == b'\n').map_or(1, |i| i + 1);
        bytes.drain(..line.min(bytes.len()));
    }
    Ok((bytes, start > 0))
}

fn line(run: &Run) -> String {
    let code = run.exit_code.map_or("-".into(), |c| c.to_string());
    let or_dash = |text: &Option<String>| text.clone().unwrap_or_else(|| "-".into());
    let fields = [
        run.id.clone(),
        run.state.as_str().into(),
        code,
        run.project.clone(),
        or_dash(&run.started_at),
        or_dash(&run.finished_at),
        run.commit
            .as_ref()
            .map_or("-".into(), |c| c.chars().take(12).collect()),
        run.task.clone(),
    ];
    let text = clean_text(&fields.join("  "), MAX_TEXT_CHARS);
    format!("{}\n", text.trim_end())
}

fn text<'a>(request: &'a Request, name: &str) -> Result<Option<&'a str>, ContractError> {
    match request.args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value)),
        Some(_) => Err(ContractError::invalid(format!("`{name}` must be a text"))),
    }
}

fn number(request: &Request, name: &str, default: u64, max: u64) -> Result<usize, ContractError> {
    let value = match request.args.get(name) {
        None | Some(Value::Null) => Some(default),
        Some(value) => value.as_u64().filter(|n| *n <= max),
    };
    value
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| ContractError::invalid(format!("`{name}` must be a number, {max} at most")))
}

/// `valid_name` of `runq`.
pub fn valid_project(name: &str) -> bool {
    let known = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    name.len() <= 64
        && name.bytes().next().is_some_and(known)
        && name.bytes().all(|b| known(b) || b == b'_' || b == b'-')
}

/// `valid_job` of `runq`: no dot and no slash, so it stays in the folder of the logs.
fn is_id(id: &str) -> bool {
    id.len() <= 100
        && id.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn is_commit(text: &str) -> bool {
    text.len() == 40
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn failed(why: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::RuntimeError, why)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    fn zone() -> TimeZone {
        TimeZone::fixed(jiff::tz::offset(2))
    }

    #[test]
    fn a_line_of_the_history_is_a_finished_run() {
        let line = "2026-12-25 12:00:00\tj1\tdemo\tunit tests\t192.0.2.1\t60\t90\t0\tdone";
        let run = past(line, &zone()).unwrap();
        assert_eq!((run.state, run.exit_code), (State::Done, Some(0)));
        assert_eq!(run.started_at.as_deref(), Some("2026-12-25T10:01:00Z"));
        assert_eq!(run.finished_at.as_deref(), Some("2026-12-25T10:02:30Z"));
        assert_eq!((run.task.as_str(), run.commit), ("unit tests", None));
        let with_commit = past(&format!("{line}\t{SHA}"), &zone()).unwrap();
        assert_eq!(with_commit.commit.as_deref(), Some(SHA));
    }

    #[test]
    fn the_outcome_and_the_code_make_the_state() {
        for (code, outcome, state) in [
            ("3", "done", State::Failed),
            ("124", "done", State::Failed),
            ("124", "timeout", State::Timeout),
            ("130", "cancelled", State::Cancelled),
            ("130", "disconnected", State::Disconnected),
        ] {
            let line = format!("2026-12-25 12:00:00\tj\tdemo\t\tlocal\t0\t1\t{code}\t{outcome}");
            assert_eq!(past(&line, &zone()).unwrap().state, state, "{outcome}");
        }
    }

    #[test]
    fn a_line_that_is_not_a_run_is_left_out() {
        for line in [
            "",
            "2026-12-25 12:00:00\tj\tdemo",
            "yesterday\tj\tdemo\t\tlocal\t0\t1\t0\tdone",
            "2026-12-25 12:00:00\t../j\tdemo\t\tlocal\t0\t1\t0\tdone",
            "2026-12-25 12:00:00\tj\tDemo\t\tlocal\t0\t1\t0\tdone",
            "2026-12-25 12:00:00\tj\tdemo\t\tlocal\t0\t1\tx\tdone",
            "2026-12-25 12:00:00\tj\tdemo\t\tlocal\t0\t1\t0\tlater",
            "2026-12-25 12:00:00\tj\tdemo\t\tlocal\t9223372036854775807\t1\t0\tdone",
        ] {
            assert_eq!(past(line, &zone()), None, "{line}");
        }
    }

    #[test]
    fn only_the_end_of_a_large_file_is_read_from_the_start_of_a_line() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f");
        for (content, max, expected, cut) in [
            ("one\ntwo\n", 100, "one\ntwo\n", false),
            ("one\ntwo\n", 8, "one\ntwo\n", false),
            ("one\ntwo\n", 6, "two\n", true),
            ("one\ntwo\n", 4, "two\n", true),
            ("abcdef", 3, "def", true),
            ("", 3, "", false),
        ] {
            std::fs::write(&file, content).unwrap();
            let read = read_end(&file, max).unwrap();
            assert_eq!(read, (expected.into(), cut), "{content:?} {max}");
        }
    }

    #[test]
    fn ids_cannot_leave_the_folder_of_the_logs() {
        for bad in ["", "../x", "a/b", "a.b", "-a", "a b", "é", &"a".repeat(101)] {
            assert!(!is_id(bad), "{bad}");
        }
        assert!(is_id("local-20261225T120000-42"));
    }

    #[test]
    fn a_command_line_becomes_the_arguments_of_a_request() {
        let parse = |command: &str, line: &str| {
            let words: Vec<_> = line.split_whitespace().collect();
            from_cli(command, &words).map(Value::Object)
        };
        for (command, line, expected) in [
            ("run.list", "", json!({})),
            (
                "run.list",
                "--project demo --limit 5",
                json!({"project": "demo", "limit": 5}),
            ),
            (
                "run.output",
                "j1 --tail 10",
                json!({"id": "j1", "tail": 10}),
            ),
        ] {
            assert_eq!(parse(command, line).unwrap(), expected, "{line}");
        }
        for (command, line) in [
            ("run.list", "demo"),
            ("run.list", "--limit"),
            ("run.list", "--limit x"),
            ("run.list", "--limit 1 --limit 2"),
            ("run.list", "--tail 1"),
            ("run.output", ""),
            ("run.output", "a b"),
        ] {
            assert!(parse(command, line).is_err(), "{command} {line}");
        }
    }
}
