//! `workspace.tests-start` and `tests-show`: the test commands the project declares, as they are
//! at the base branch, run on a runner through `runq-remote` from the worktree, or in a container on
//! a workstation without a runner ([`tests_here`]).
//!
//! They need the operator's approval, as `up` and `down`: their argv and the files it names. Like
//! an agent session, a run is handed to a supervisor process and outlives the call. `passed` is
//! only ever said of a clean worktree whose every declared command ended with status 0.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::request::{Actor, Request};
use spillway_common::workspace::WorkspaceState;
use spillway_engine::WorkspaceNames;

use super::agent::{end_processes, lock_soon, now, MARKER, POLL, STOP_WAIT};
use super::approval::{self, Hook};
use super::declared;
use super::exec::{self, Spec};
use super::git::Git;
use super::project;
use super::store::{create_private_dir, write_atomically};
use super::{internal, runtime, tests_here, up, Context, Output};
use crate::machine::{read_bounded, Machine};

const PROGRAM: &str = "runq-remote";
const MAX_STATE_BYTES: u64 = 64 * 1024;
const MAX_LOG_BYTES: u64 = 2 << 20;
const MAX_LINE_CHARS: usize = 2000;
/// Above the runner's own limit (3 h by default), queueing included.
const LIMIT: Duration = Duration::from_secs(24 * 3600);
/// `EX_UNAVAILABLE`: nothing ran.
const UNREACHABLE: i32 = 69;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Run {
    pub marker: String,
    pub base: String,
    /// The head of the worktree when the run started.
    pub commit: String,
    /// Name and argv of each declared command.
    pub commands: Vec<(String, Vec<String>)>,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub outcome: Option<String>,
    /// The command that did not end well.
    pub command: Option<String>,
    pub exit_code: Option<i32>,
    pub supervisor: Option<i32>,
}

#[derive(Debug, Serialize)]
pub struct TestsStatus {
    pub slug: String,
    /// `running` or `exited`.
    pub state: &'static str,
    /// `passed`, `red`, `runner_unreachable`, `timeout`, `cancelled`, `error`, or `none` when the
    /// project declares no test.
    pub outcome: Option<String>,
    pub commit: Option<String>,
    pub base: Option<String>,
    pub command: Option<String>,
    pub exit_code: Option<i32>,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    /// The end of the output.
    pub lines: Vec<String>,
}

/// The files of one run, in a folder of its own.
pub(super) struct Files {
    pub dir: PathBuf,
}

impl Files {
    fn new(state: &Path, slug: &str) -> Self {
        Self {
            dir: state.join("tests").join(slug),
        }
    }

    fn state(&self) -> PathBuf {
        self.dir.join("run.json")
    }
    fn lock(&self) -> PathBuf {
        self.dir.join("run.lock")
    }
    fn log(&self) -> PathBuf {
        self.dir.join("log")
    }

    pub fn load(&self) -> Result<Option<Run>, ContractError> {
        match read_bounded(&self.state(), MAX_STATE_BYTES) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|_| internal("the state of the test run cannot be understood")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(internal(format!("cannot read the test run: {e}"))),
        }
    }

    pub fn save(&self, run: &Run) -> Result<(), ContractError> {
        let text = serde_json::to_vec(run).map_err(|e| internal(e.to_string()))?;
        write_atomically(&self.state(), &text, 0o600)
            .map_err(|e| internal(format!("cannot write the test run: {e}")))
    }

    /// Create the folder, and open the lock its supervisor holds.
    pub fn open_lock(&self) -> Result<File, ContractError> {
        create_private_dir(&self.dir)
            .map_err(|e| internal(format!("cannot create the run: {e}")))?;
        let mut options = OpenOptions::new();
        options.create(true).truncate(false).read(true).write(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options
            .open(self.lock())
            .map_err(|e| internal(format!("cannot open the run lock: {e}")))
    }

    pub fn supervised(&self) -> bool {
        File::open(self.lock()).is_ok_and(|f| f.try_lock_shared().is_err())
    }
}

/// `runq-remote` of the system folders, else of the account.
pub(super) fn program(machine: &Machine) -> Option<PathBuf> {
    machine
        .program(PROGRAM)
        .filter(|p| p.is_file())
        .or_else(|| {
            machine
                .in_home(".local/bin/runq-remote")
                .filter(|p| p.is_file())
        })
}

/// The run as it stands, whether it goes on, and the end of its output.
pub(super) fn look(
    files: &Files,
    tail: usize,
) -> Result<(Option<Run>, bool, Vec<String>), ContractError> {
    let mut run = files.load()?;
    let mut running = false;
    if run.as_ref().is_some_and(|r| r.finished_at.is_none()) {
        running = files.supervised();
        if !running {
            // Read again: the supervisor may just have finished.
            run = files.load()?;
            if let Some(gone) = run.as_mut().filter(|r| r.finished_at.is_none()) {
                gone.outcome = Some("error".into());
            }
        }
    }
    let mut lines = VecDeque::new();
    if let Ok(bytes) = read_bounded(&files.log(), MAX_LOG_BYTES * 2) {
        for line in String::from_utf8_lossy(&bytes).lines() {
            lines.push_back(line.to_string());
            if lines.len() > tail {
                lines.pop_front();
            }
        }
    }
    Ok((run, running, lines.into()))
}

fn status(files: &Files, slug: &str, tail: usize) -> Result<Output, ContractError> {
    let (run, running, lines) = look(files, tail)?;
    let run = run.as_ref();
    Ok(Output::Tests(Box::new(TestsStatus {
        slug: slug.into(),
        state: if running { "running" } else { "exited" },
        outcome: run.and_then(|r| r.outcome.clone()),
        commit: run.map(|r| r.commit.clone()),
        base: run.map(|r| r.base.clone()),
        command: run.and_then(|r| r.command.clone()),
        exit_code: run.and_then(|r| r.exit_code),
        started_at: run.map(|r| r.started_at.clone()),
        finished_at: run.and_then(|r| r.finished_at.clone()),
        lines,
    })))
}

pub async fn start(
    context: &Context<'_>,
    request: &Request,
    slug: &str,
    base: &str,
) -> Result<Output, ContractError> {
    if !matches!(request.actor, Actor::Operator | Actor::Orchestrator) {
        return Err(ContractError::new(
            ErrorCode::NotPermitted,
            "workspace.tests-start is for the operator and the orchestrator",
        ));
    }
    context.store.load(slug)?;
    let _repositories = context.store.lock_repositories()?;
    let _lock = context.store.lock_workspace(slug)?;
    let record = context.store.load(slug)?;
    if record.state != WorkspaceState::Running {
        return Err(ContractError::new(
            ErrorCode::WorkspaceNotReady,
            "the workspace is not ready: run `workspace up` first",
        ));
    }
    let project = up::present_worktree(context, &record).await?;
    let files = Files::new(context.store.dir(), slug);
    let busy = || ContractError::new(ErrorCode::Busy, "the tests of this workspace are running");
    // A supervisor that wrote its end still holds the lock for an instant: not a run.
    let ended = files.load()?.is_some_and(|r| r.finished_at.is_some());
    if files.supervised() && !ended {
        return Err(busy());
    }

    let git = Git::new(context.machine)?;
    let base_commit = declared::base_commit(&git, &project.repo, base).await?;
    let commands = match declared::definition_text(&git, &project.repo, &base_commit).await? {
        Some(text) => project::test_commands(&text)?,
        None => Vec::new(),
    };
    // What runs is what will be published.
    if !commands.is_empty() && git.dirty_files(&record.worktree).await? > 0 {
        return Err(ContractError::new(
            ErrorCode::WorktreeDirty,
            "the worktree has changes that are not committed: tests run on what is committed",
        ));
    }
    for (name, argv) in &commands {
        let hook = Hook::of_test(name);
        let worktree = &record.worktree;
        approval::check(
            context,
            &record.project,
            Some(slug),
            &hook,
            argv,
            worktree,
            &[],
        )?;
    }
    if !commands.is_empty() && tests_here::applies(context) {
        let engine = context.engine_for_changes()?;
        tests_here::ready(context, engine.as_ref(), &git, &project, &base_commit).await?;
    } else if !commands.is_empty() && program(context.machine).is_none() {
        return Err(ContractError::new(
            ErrorCode::NotConfigured,
            "runq-remote is not installed on this environment",
        ));
    }

    let lock = files.open_lock()?;
    if ended {
        lock_soon(&lock).map_err(|()| busy())?;
    } else {
        lock.try_lock().map_err(|_| busy())?;
    }
    let _ = fs::remove_file(files.log());
    let started_at = now();
    let none = commands.is_empty();
    let mut run = Run {
        marker: format!("{slug}/tests-{started_at}-{}", std::process::id()),
        base: base.into(),
        commit: git.commit_of(&record.worktree, "HEAD").await?,
        commands,
        started_at: started_at.clone(),
        finished_at: none.then_some(started_at),
        outcome: none.then(|| "none".into()),
        command: None,
        exit_code: None,
        supervisor: None,
    };
    files.save(&run)?;
    if !none {
        hand_over(&files, &mut run, lock, ["tests", "supervise", slug])?;
    }
    status(&files, slug, 0)
}

/// Leave the run to a process that outlives this one: `spillway-env <args>`.
pub(super) fn hand_over(
    files: &Files,
    run: &mut Run,
    lock: File,
    args: [&str; 3],
) -> Result<(), ContractError> {
    // The supervisor gets the locked file as its standard input, and the lock with it.
    let spawned = std::env::current_exe().and_then(|exe| {
        std::process::Command::new(exe)
            .args(args)
            .env_remove(MARKER)
            .current_dir("/")
            .stdin(Stdio::from(lock))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    });
    if let Err(e) = spawned {
        run.finished_at = Some(now());
        run.outcome = Some("error".into());
        files.save(run)?;
        return Err(runtime(format!("cannot start the run: {e}")));
    }
    Ok(())
}

pub fn show(context: &Context<'_>, slug: &str, tail: u32) -> Result<Output, ContractError> {
    context.store.load(slug)?;
    status(&Files::new(context.store.dir(), slug), slug, tail as usize)
}

/// End the run of a workspace, its supervisor included: once this returns, nothing of it writes in
/// its folder. Its container is removed by [`forget`].
pub async fn end(context: &Context<'_>, slug: &str) -> Result<(), ContractError> {
    let files = Files::new(context.store.dir(), slug);
    let started = Instant::now();
    // It may not have said its number yet, or be leaving by itself: look again until it is gone.
    while files.supervised() {
        if let Some(run) = files.load()?.filter(|r| r.finished_at.is_none()) {
            if let Some(supervisor) = run.supervisor {
                end_supervised(&run.marker, supervisor);
            }
        }
        if started.elapsed() > STOP_WAIT {
            return Err(runtime("the tests of the workspace did not stop"));
        }
        tokio::time::sleep(POLL).await;
    }
    Ok(())
}

/// Held first, so that it starts nothing more and keeps its number, which names its session.
fn end_supervised(marker: &str, supervisor: i32) {
    #[cfg(unix)]
    {
        use rustix::process::{kill_process, Pid, Signal};
        if let Some(pid) = Pid::from_raw(supervisor) {
            let _ = kill_process(pid, Signal::STOP);
            end_processes(marker, Some(supervisor));
            let _ = kill_process(pid, Signal::KILL);
        }
    }
    #[cfg(not(unix))]
    end_processes(marker, Some(supervisor));
}

/// Remove what the run of a removed workspace leaves, once it is ended ([`end`]).
pub async fn forget(context: &Context<'_>, slug: &str) -> Result<(), ContractError> {
    let files = Files::new(context.store.dir(), slug);
    tests_here::forget(context, slug, &files.dir).await?;
    match fs::remove_dir_all(&files.dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            Err(internal(format!("cannot delete the test run: {e}")))
        }
        _ => Ok(()),
    }
}

/// `N` of the runner's `runq: end of <task>: code N, done, <s> s`: said only of a command that
/// ran to its end, by every version of `runq`.
fn job_status(line: &str) -> Option<i32> {
    let (_, rest) = line.strip_prefix("runq: end of ")?.split_once(": code ")?;
    let (code, rest) = rest.split_once(", ")?;
    rest.starts_with("done, ").then(|| code.parse().ok())?
}

/// The body of the supervisor (`spillway-env tests supervise <slug>`).
pub async fn supervise(context: &Context<'_>, slug: &str) -> Result<(), ContractError> {
    let leader = lead();
    WorkspaceNames::new(slug).map_err(|_| ContractError::invalid("invalid workspace slug"))?;
    let files = Files::new(context.store.dir(), slug);
    let mut run = files
        .load()?
        .filter(|r| r.finished_at.is_none())
        .ok_or_else(|| ContractError::invalid("no test run to supervise"))?;
    let record = context.store.load(slug)?;
    // Said before the wait for the turn, so that the run can be ended meanwhile.
    run.supervisor = leader;
    files.save(&run)?;
    let mut here = match tests_here::applies(context) {
        true => Some(
            tests_here::Here::prepare(context, &record, &run.base, &run.commit, &files.dir)
                .await
                .map_err(|e| e.message),
        ),
        false => None,
    };
    let tree = match &here {
        Some(Ok(here)) => here.tree(),
        _ => record.worktree.clone(),
    };
    let place = Place {
        project: &record.project,
        worktree: &tree,
        slug: Some(&record.slug),
        label: slug,
        hook: &Hook::of_test,
    };
    let done = execute(context, &files, &mut run, leader, &place, here.as_mut()).await;
    if let Some(Ok(here)) = here {
        here.end().await;
    }
    done?;
    files.save(&run)
}

/// Lead a session of its own, so that everything it starts can be ended with it.
pub(super) fn lead() -> Option<i32> {
    #[cfg(unix)]
    return rustix::process::setsid()
        .ok()
        .map(|pid| pid.as_raw_nonzero().get());
    #[cfg(not(unix))]
    None
}

/// Where the commands of a run are run from, and what they are called.
pub(super) struct Place<'a> {
    pub project: &'a str,
    pub worktree: &'a Path,
    /// The workspace, if the worktree is one.
    pub slug: Option<&'a str>,
    /// What the runner shows.
    pub label: &'a str,
    /// Under what each command was approved.
    pub hook: &'a dyn Fn(&str) -> Hook,
}

/// Run the commands on the runner, or `here` on this environment, until one does not end well, and set how it ended. The caller
/// saves it.
pub(super) async fn execute(
    context: &Context<'_>,
    files: &Files,
    run: &mut Run,
    leader: Option<i32>,
    place: &Place<'_>,
    mut here: Option<&mut Result<tests_here::Here<'_>, String>>,
) -> Result<(), ContractError> {
    run.supervisor = leader;
    files.save(run)?;

    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut log = options.open(files.log()).ok();
    let mut written = 0;
    let mut write = |line: &str| {
        // The end matters most, but a run that prints without end stops being kept.
        if written < MAX_LOG_BYTES * 2 - MAX_LINE_CHARS as u64 * 4 {
            if let Some(file) = &mut log {
                let line: String = line.chars().take(MAX_LINE_CHARS).collect();
                written += line.len() as u64 + 1;
                let _ = writeln!(file, "{line}");
            }
        }
    };

    let base = format!("origin/{}", run.base);
    let env = [
        (MARKER, run.marker.as_str()),
        ("SPILLWAY_RUNQ_BASE", base.as_str()),
        ("SPILLWAY_WORKSPACE_SLUG", place.slug.unwrap_or_default()),
    ];
    let env = &env[..if place.slug.is_some() { 3 } else { 2 }];
    let mut outcome = "passed";
    let (mut command, mut exit_code) = (None, None);
    for (name, argv) in &run.commands {
        // The status of this command, if the runner says it ran to its end.
        let mut ran = None;
        // Last thing before the execution, on the very arguments that are run.
        let approved = approval::check(
            context,
            place.project,
            place.slug,
            &(place.hook)(name),
            argv,
            place.worktree,
            &[],
        );
        let done = match (approved, here.as_deref_mut(), program(context.machine)) {
            (_, Some(Err(why)), _) => Err(why.clone()),
            (Err(e), _, _) => Err(e.message),
            (Ok(()), Some(Ok(here)), _) => here.run(argv, &mut write).await.map(|(code, own)| {
                ran = code.filter(|_| own);
                code
            }),
            (Ok(()), None, None) => Err("runq-remote is not installed".into()),
            (Ok(()), None, Some(program)) => {
                let mut args = ["--label", place.label, "--"].map(OsStr::new).to_vec();
                args.extend(argv.iter().map(OsStr::new));
                let spec = Spec {
                    program: &program,
                    args: &args,
                    cwd: place.worktree,
                    env,
                    limit: LIMIT,
                };
                let mut read = |line: &str| {
                    ran = job_status(line).or(ran);
                    write(line);
                };
                exec::stream(context.machine, &spec, &mut read).await
            }
        };
        outcome = match &done {
            Ok(Some(0)) => continue,
            // The command's own status, whatever the number.
            Ok(Some(code)) if ran == Some(*code) => "red",
            Ok(Some(UNREACHABLE)) => "runner_unreachable",
            Ok(Some(124)) => "timeout",
            Ok(Some(130)) | Ok(None) => "cancelled",
            // `runq-remote` or the runner failed: the command did not run to its end.
            Ok(Some(_)) => "error",
            Err(why) => {
                write(&format!("spillway-env: {why}"));
                "error"
            }
        };
        command = Some(name.clone());
        exit_code = done.ok().flatten();
        break;
    }
    end_processes(&run.marker, leader);
    run.outcome = Some(outcome.into());
    run.command = command;
    run.exit_code = exit_code;
    run.finished_at = Some(now());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::job_status;

    #[test]
    fn only_the_end_of_a_command_that_ran_gives_its_status() {
        let line = |how: &str| format!("runq: end of box-1-2: code 2, {how}, 3 s");
        assert_eq!(job_status(&line("done")), Some(2));
        for how in ["timeout", "cancelled", "disconnected"] {
            assert_eq!(job_status(&line(how)), None, "{how}");
        }
        assert_eq!(job_status("runq: request refused"), None);
    }
}
