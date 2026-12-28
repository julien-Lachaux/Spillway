//! `agent.*`: one detached agent session per workspace, in its worktree.
//!
//! `agent.start` hands the session to a supervisor, this program run again in its own process
//! session, so that it goes on when the caller and its connection are gone. The supervisor
//! holds the session's lock for as long as it lives. The agent and everything it starts are
//! found again by the supervisor's Unix session while it lives, and by the
//! `SPILLWAY_AGENT_SESSION` they carry, which also finds those that left that session, or whose
//! supervisor died.
//!
//! What a session reports and prints is untrusted.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::request::{Actor, Request};
use spillway_common::workspace::WorkspaceState;
use spillway_engine::{clean_text, WorkspaceNames};
use spillway_log::fields;
use spillway_project::definition::{DEFINITION_PATH, MAX_BYTES};

use super::contained::{self, Isolation};
use super::exec::{self, Spec};
use super::git::Git;
use super::store::{create_private_dir, write_atomically, Record};
use super::{
    commit, declared, instructions, internal, project, provider, runtime, sandboxed, up, Context,
    Output,
};
use crate::machine::{read_bounded, read_untrusted};
use crate::projects::{self, Mode};
use crate::settings;
use crate::trust::Trusted;

const FORMAT: u32 = 1;
/// The variable that marks the processes of a session.
pub(super) const MARKER: &str = "SPILLWAY_AGENT_SESSION";
const MAX_BRIEF_BYTES: usize = 64 * 1024;
const MAX_TIMEOUT_SECONDS: u64 = 24 * 3600;
const MAX_ATTEMPT: u64 = 1000;
/// One log file; the one before it is kept too.
const MAX_LOG_BYTES: u64 = 2 << 20;
const MAX_STATE_BYTES: u64 = 64 * 1024;
const MAX_REPORT_BYTES: u64 = 4096;
/// Time a session has to end once asked, before it is killed.
const STOP_GRACE: Duration = Duration::from_secs(5);
const STOP_WAIT: Duration = Duration::from_secs(10);
/// The same for a container, which may still be starting.
const CONTAINER_STOP_WAIT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// Exit statuses of a provider's command that say more than "it failed".
const GAVE_UP: i32 = 3;
const QUOTA: i32 = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Session {
    format: u32,
    marker: String,
    role: String,
    provider: String,
    model: String,
    attempt: u64,
    timeout_seconds: u64,
    worktree: PathBuf,
    started_at: String,
    finished_at: Option<String>,
    exit_code: Option<i32>,
    outcome: Option<String>,
    tokens_in: Option<u64>,
    tokens_out: Option<u64>,
    /// In a container of its own.
    #[serde(default)]
    container: bool,
    /// In a sandbox: its processes are found like those of a standard one.
    #[serde(default)]
    sandbox: bool,
    /// The supervisor's process, leader of the Unix session of the agent.
    supervisor: Option<i32>,
}

/// What `agent.start`, `show` and `stop` answer. Without any session, everything but the slug
/// and the state is `null`.
#[derive(Debug, Serialize)]
pub struct AgentStatus {
    pub slug: String,
    pub state: &'static str,
    pub role: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub attempt: Option<u64>,
    pub exit_code: Option<i32>,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub tokens_in: Option<u64>,
    pub tokens_out: Option<u64>,
    pub outcome: Option<String>,
}

pub(super) fn now() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .and_then(spillway_engine::Timestamp::from_unix)
        .map(|t| t.to_string())
        .unwrap_or_default()
}

fn io_error(what: &str, e: io::Error) -> ContractError {
    internal(format!("{what}: {e}"))
}

/// The files of the session of one workspace.
struct Files {
    dir: PathBuf,
}

impl Files {
    /// `state` is the state folder; `slug` is checked to be a workspace slug.
    fn new(state: &Path, slug: &str) -> Self {
        Self {
            dir: state.join("agents").join(slug),
        }
    }

    fn state(&self) -> PathBuf {
        self.dir.join("session.json")
    }
    fn lock(&self) -> PathBuf {
        self.dir.join("session.lock")
    }
    fn brief(&self) -> PathBuf {
        self.dir.join("brief")
    }
    fn instructions(&self) -> PathBuf {
        self.dir.join("instructions.md")
    }
    fn log(&self) -> PathBuf {
        self.dir.join("log")
    }
    fn old_log(&self) -> PathBuf {
        self.dir.join("log.1")
    }
    fn report(&self) -> PathBuf {
        self.dir.join("report.json")
    }

    fn load(&self) -> Result<Option<Session>, ContractError> {
        match read_bounded(&self.state(), MAX_STATE_BYTES) {
            Ok(bytes) => serde_json::from_slice::<Session>(&bytes)
                .ok()
                .filter(|s| s.format == FORMAT)
                .map(Some)
                .ok_or_else(|| internal("the state of the session cannot be understood")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(io_error("cannot read the session", e)),
        }
    }

    fn save(&self, session: &Session) -> Result<(), ContractError> {
        let text = serde_json::to_vec(session).map_err(|e| internal(e.to_string()))?;
        write_atomically(&self.state(), &text, 0o600)
            .map_err(|e| io_error("cannot write the session", e))
    }

    fn open_lock(&self) -> Result<File, ContractError> {
        create_private_dir(&self.dir).map_err(|e| io_error("cannot create the session", e))?;
        let mut options = OpenOptions::new();
        options.create(true).truncate(false).read(true).write(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options
            .open(self.lock())
            .map_err(|e| io_error("cannot open the session lock", e))
    }

    /// Whether a supervisor holds the session.
    fn supervised(&self) -> bool {
        match File::open(self.lock()) {
            Ok(file) => file.try_lock_shared().is_err(),
            Err(_) => false,
        }
    }

    fn alive(&self, session: &Session) -> bool {
        session.finished_at.is_none()
            && (self.supervised() || !processes(&session.marker, None).is_empty())
    }
}

/// The processes of a session, this one excepted: those of this account that carry `marker`,
/// and those of the Unix session `leader`, which must be a living supervisor's (a dead one's
/// number may be another's by now).
#[cfg(target_os = "linux")]
fn processes(marker: &str, leader: Option<i32>) -> Vec<i32> {
    let wanted = format!("{MARKER}={marker}");
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    let own = i32::try_from(std::process::id()).ok();
    let in_session = |pid: i32| {
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return false;
        };
        // After the name, which may hold anything: state, parent, group, session.
        let mut fields = stat
            .rsplit(')')
            .next()
            .unwrap_or_default()
            .split_whitespace();
        let running = fields.next() != Some("Z");
        running && leader.is_some() && fields.nth(2).and_then(|f| f.parse().ok()) == leader
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().to_str()?.parse::<i32>().ok())
        .filter(|pid| Some(*pid) != own && Some(*pid) != leader)
        // Another account's `environ` cannot be read.
        .filter(|pid| {
            in_session(*pid)
                || fs::read(format!("/proc/{pid}/environ"))
                    .is_ok_and(|env| env.split(|b| *b == 0).any(|v| v == wanted.as_bytes()))
        })
        .collect()
}

#[cfg(not(target_os = "linux"))]
fn processes(_marker: &str, _leader: Option<i32>) -> Vec<i32> {
    Vec::new()
}

/// Ask every process of the session to end, then kill what is left.
pub(super) fn end_processes(marker: &str, leader: Option<i32>) {
    #[cfg(unix)]
    {
        use rustix::process::{kill_process, Pid, Signal};
        let signal = |signal| {
            let found = processes(marker, leader);
            for pid in found.iter().filter_map(|pid| Pid::from_raw(*pid)) {
                let _ = kill_process(pid, signal);
            }
            found.is_empty()
        };
        if signal(Signal::TERM) {
            return;
        }
        let started = Instant::now();
        while started.elapsed() < STOP_GRACE && !processes(marker, leader).is_empty() {
            std::thread::sleep(POLL);
        }
        signal(Signal::KILL);
    }
}

fn status(files: &Files, slug: &str) -> Result<AgentStatus, ContractError> {
    let mut session = files.load()?;
    let mut running = false;
    if let Some(open) = session.as_ref().filter(|s| s.finished_at.is_none()) {
        running = files.alive(open);
        if !running {
            // Read again: the supervisor may just have finished.
            session = files.load()?;
            if let Some(gone) = session.as_mut().filter(|s| s.finished_at.is_none()) {
                gone.outcome = Some("error".into());
            }
        }
    }
    let state = if running { "running" } else { "exited" };
    let Some(s) = session else {
        return Ok(AgentStatus {
            slug: slug.into(),
            state,
            role: None,
            provider: None,
            model: None,
            attempt: None,
            exit_code: None,
            started_at: None,
            finished_at: None,
            tokens_in: None,
            tokens_out: None,
            outcome: None,
        });
    };
    Ok(AgentStatus {
        slug: slug.into(),
        state,
        role: Some(s.role),
        provider: Some(s.provider),
        model: Some(s.model),
        attempt: Some(s.attempt),
        exit_code: s.exit_code,
        started_at: Some(s.started_at),
        finished_at: s.finished_at,
        tokens_in: s.tokens_in,
        tokens_out: s.tokens_out,
        outcome: s.outcome,
    })
}

fn output(files: &Files, slug: &str) -> Result<Output, ContractError> {
    status(files, slug).map(|s| Output::Agent(Box::new(s)))
}

/// Starting and stopping agents is not for the agents: a policy, the actor being declared.
fn not_for_agents(request: &Request) -> Result<(), ContractError> {
    if matches!(request.actor, Actor::Operator | Actor::Orchestrator) {
        Ok(())
    } else {
        Err(ContractError::new(
            ErrorCode::NotPermitted,
            format!(
                "{} is for the operator and the orchestrator",
                request.command
            ),
        ))
    }
}

/// How the project isolates its agents: `None` for the shared account. Its definition is read at
/// the default base branch, which an edit in a worktree does not change, and in the worktree, for
/// a branch that asks for isolation itself: either is enough, and the base branch's is followed.
/// One that cannot be read is an error, never a fallback to the environment.
pub async fn isolation(
    context: &Context<'_>,
    record: &Record,
) -> Result<Option<Isolation>, ContractError> {
    let unreadable = || {
        ContractError::new(
            ErrorCode::NotConfigured,
            "the project definition cannot be read, so how it isolates its agents is unknown",
        )
        .detail("slug", record.slug.as_str())
    };
    let repo = project::resolve(&context.root, &record.project)?.repo;
    let git = Git::new(context.machine)?;
    let start = git.default_start(&repo).await?;
    let base = start.strip_prefix("refs/remotes/origin/").unwrap_or(&start);
    let commit = declared::base_commit(&git, &repo, base)
        .await
        .map_err(|_| unreadable())?;
    let at_base = declared::definition_text(&git, &repo, &commit)
        .await
        .map_err(|_| unreadable())?;
    let in_worktree = match fs::symlink_metadata(record.worktree.join(DEFINITION_PATH)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        _ => Some(
            project::inside(&record.worktree, DEFINITION_PATH)
                .and_then(|file| read_bounded(&file, MAX_BYTES as u64).ok())
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .ok_or_else(unreadable)?,
        ),
    };
    let mut asked = None;
    for text in [at_base, in_worktree].into_iter().flatten() {
        match projects::mode(&text).ok_or_else(unreadable)? {
            Mode::Standard => {}
            mode => {
                asked.get_or_insert(Isolation::new(mode, text));
            }
        }
    }
    Ok(asked)
}

/// Refuse an agent of the shared account where the operator requires a sandbox or a container.
async fn may_share_the_account(
    context: &Context<'_>,
    project: &project::Project,
    top_level: bool,
) -> Result<(), ContractError> {
    let git = Git::new(context.machine)?;
    let repository = git.repository(&project.repo).await?;
    let settings = &context.settings;
    let trusted = Trusted::load(context.machine, settings);
    let required =
        projects::isolation_required(settings, &trusted, &context.root, repository.as_deref());
    if !required.applies(top_level) {
        return Ok(());
    }
    let name = repository.as_deref().unwrap_or(&project.name);
    Err(
        ContractError::new(ErrorCode::NotPermitted, required.refusal(name))
            .detail("reason", "isolation_required"),
    )
}

/// Whether an agent is at work in the workspace.
pub async fn is_busy(context: &Context<'_>, slug: &str) -> Result<bool, ContractError> {
    let files = Files::new(context.store.dir(), slug);
    let Some(session) = files.load()? else {
        return Ok(false);
    };
    if files.alive(&session) {
        return Ok(true);
    }
    // Its supervisor is gone: the container may not be.
    if !session.container || session.finished_at.is_some() {
        return Ok(false);
    }
    let engine = context.engine()?;
    let running = contained::running(engine.as_ref(), slug).await;
    Ok(running.map_err(runtime)?.is_some())
}

/// Lock the file of a run that is over, waiting a little for its supervisor to leave.
pub(super) fn lock_soon(file: &File) -> Result<(), ()> {
    let started = Instant::now();
    while file.try_lock().is_err() {
        if started.elapsed() > STOP_WAIT {
            return Err(());
        }
        std::thread::sleep(POLL);
    }
    Ok(())
}

/// Remove the files of the session of a removed workspace: they may hold private code.
pub fn forget(context: &Context<'_>, slug: &str) -> Result<(), ContractError> {
    match fs::remove_dir_all(Files::new(context.store.dir(), slug).dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            Err(io_error("cannot delete the session", e))
        }
        _ => Ok(()),
    }
}

struct Asked<'a> {
    role: &'a str,
    provider: &'a str,
    model: &'a str,
    brief: &'a str,
    attempt: u64,
    timeout_seconds: u64,
    /// The task is at the level the operator validates.
    top_level: bool,
}

fn asked(args: &Map<String, Value>) -> Result<Asked<'_>, ContractError> {
    let wrong = |name: &str, why: String| {
        ContractError::invalid(format!("agent.start: `{name}` {why}")).detail("argument", name)
    };
    let text = |name: &str| {
        args.get(name)
            .and_then(Value::as_str)
            .ok_or_else(|| wrong(name, "is required, as a string".into()))
    };
    let number = |name: &str, max: u64| {
        args.get(name)
            .and_then(Value::as_u64)
            .filter(|n| (1..=max).contains(n))
            .ok_or_else(|| wrong(name, format!("must be a number from 1 to {max}")))
    };
    let role = text("role")?;
    fields::one_of("`role`", role, &fields::AGENTS).map_err(ContractError::invalid)?;
    // It may end up on a command line: no space, no leading dash.
    let model = text("model")?;
    let plain = |c: char| c.is_ascii_alphanumeric() || "._:/-@".contains(c);
    if model.len() > 128
        || !model.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !model.chars().all(plain)
    {
        return Err(wrong("model", "is not a model identifier".into()));
    }
    let brief = text("brief")?;
    if brief.is_empty() || brief.len() > MAX_BRIEF_BYTES {
        return Err(wrong(
            "brief",
            format!("must be 1 to {MAX_BRIEF_BYTES} bytes"),
        ));
    }
    Ok(Asked {
        role,
        provider: text("provider")?,
        model,
        brief,
        attempt: number("attempt", MAX_ATTEMPT)?,
        timeout_seconds: number("timeout_seconds", MAX_TIMEOUT_SECONDS)?,
        top_level: match args.get("top_level") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            Some(_) => return Err(wrong("top_level", "must be true or false".into())),
        },
    })
}

pub async fn start(
    context: &Context<'_>,
    request: &Request,
    slug: &str,
) -> Result<Output, ContractError> {
    not_for_agents(request)?;
    let asked = asked(&request.args)?;
    let providers = provider::load(context.machine, context.settings.kind)?;
    let unusable = || {
        ContractError::new(
            ErrorCode::NotConfigured,
            "this environment has no usable command for this provider (providers.toml)",
        )
    };
    let configured = providers.get(asked.provider).ok_or_else(unusable)?;

    // Against a `down` of the same workspace, and against another `start`.
    context.store.load(slug)?;
    let _repositories = context.store.lock_repositories()?;
    let _lock = context.store.lock_workspace(slug)?;
    let record = context.store.load(slug)?;
    if record.state != WorkspaceState::Running {
        return Err(ContractError::new(
            ErrorCode::WorkspaceNotReady,
            "the workspace is not ready: run `workspace up` first",
        )
        .detail("slug", slug));
    }
    let project = up::present_worktree(context, &record).await?;
    let isolation = isolation(context, &record).await?;
    match &isolation {
        None => {
            may_share_the_account(context, &project, asked.top_level).await?;
            provider::program(context.machine, &configured.command[0]).ok_or_else(unusable)?;
        }
        Some(isolation) => {
            let git = Git::new(context.machine)?;
            commit::check(&git, &project.repo, &record.worktree).await?;
            if isolation.mode == Mode::Sandbox {
                sandboxed::ready(context, asked.provider).await?;
            } else {
                let engine = context.engine_for_changes()?;
                let engine = engine.as_ref();
                contained::ready(context, engine, isolation, asked.provider, asked.role).await?;
            }
        }
    }

    let told = instructions::of(context, &project, asked.role).await?;

    let files = Files::new(context.store.dir(), slug);
    let busy = || {
        ContractError::new(ErrorCode::Busy, "an agent is at work in this workspace")
            .detail("slug", slug)
    };
    if is_busy(context, slug).await? {
        return Err(busy());
    }
    let lock = files.open_lock()?;
    // A supervisor that wrote its end holds the lock for an instant more.
    lock_soon(&lock).map_err(|()| busy())?;
    for old in [files.log(), files.old_log(), files.report()] {
        match fs::remove_file(old) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                return Err(io_error("cannot clear the session", e))
            }
            _ => {}
        }
    }
    write_atomically(&files.brief(), asked.brief.as_bytes(), 0o600)
        .map_err(|e| io_error("cannot write the brief", e))?;
    write_atomically(&files.instructions(), told.text.as_bytes(), 0o600)
        .map_err(|e| io_error("cannot write the instructions", e))?;
    if !told.defined {
        let mut log = Log::new(&files);
        log.line(&format!(
            "spillway-env: the base branch has no definition of {}: run `spillway-project sync`",
            asked.role
        ));
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let session = Session {
        format: FORMAT,
        marker: format!("{slug}/{nanos}-{}", std::process::id()),
        role: asked.role.into(),
        provider: asked.provider.into(),
        model: asked.model.into(),
        attempt: asked.attempt,
        timeout_seconds: asked.timeout_seconds,
        worktree: record.worktree.clone(),
        started_at: now(),
        finished_at: None,
        exit_code: None,
        outcome: None,
        tokens_in: None,
        tokens_out: None,
        container: isolation
            .as_ref()
            .is_some_and(|i| i.mode == Mode::Container),
        sandbox: isolation.as_ref().is_some_and(|i| i.mode == Mode::Sandbox),
        supervisor: None,
    };
    files.save(&session)?;
    if let Err(e) = spawn_supervisor(slug, lock) {
        let mut session = session;
        session.finished_at = Some(now());
        session.outcome = Some("error".into());
        files.save(&session)?;
        return Err(runtime(format!("cannot start the session: {e}")));
    }
    output(&files, slug)
}

/// The supervisor gets the locked file as its standard input: the lock passes to it with no
/// moment without a holder. It is not waited for.
fn spawn_supervisor(slug: &str, lock: File) -> io::Result<()> {
    std::process::Command::new(std::env::current_exe()?)
        .args(["agent", "supervise", slug])
        .env_remove(MARKER)
        .current_dir("/")
        .stdin(Stdio::from(lock))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
}

pub fn show(context: &Context<'_>, slug: &str) -> Result<Output, ContractError> {
    context.store.load(slug)?;
    output(&Files::new(context.store.dir(), slug), slug)
}

pub async fn stop(
    context: &Context<'_>,
    request: &Request,
    slug: &str,
) -> Result<Output, ContractError> {
    not_for_agents(request)?;
    context.store.load(slug)?;
    let _lock = context.store.lock_workspace(slug)?;
    let files = Files::new(context.store.dir(), slug);
    let session = files.load()?;
    if session
        .as_ref()
        .is_some_and(|s| s.container && s.finished_at.is_none())
    {
        stop_contained(context, &files, slug).await?;
    } else if let Some(session) = session.filter(|s| files.alive(s)) {
        let started = Instant::now();
        // The supervisor may not have started the agent yet: look again until it is gone.
        while files.alive(&session) {
            let leader = files
                .load()?
                .and_then(|s| s.supervisor)
                .filter(|_| files.supervised());
            end_processes(&session.marker, leader);
            if started.elapsed() > STOP_WAIT {
                return Err(runtime("the session did not stop"));
            }
            std::thread::sleep(POLL);
        }
        if session.sandbox {
            // Its supervisor did it, unless it was gone.
            contained::forget(&files.dir).map_err(|e| io_error("cannot clear the session", e))?;
        }
    }
    output(&files, slug)
}

/// The supervisor of a container sees it end, keeps its output and removes it. Without a
/// supervisor, this does.
async fn stop_contained(
    context: &Context<'_>,
    files: &Files,
    slug: &str,
) -> Result<(), ContractError> {
    let engine = context.engine_for_changes()?;
    let started = Instant::now();
    while files.supervised() {
        // It may not be there yet: look again until its supervisor is gone.
        if let Ok(Some(id)) = contained::running(engine.as_ref(), slug).await {
            // It may also end by itself.
            let _ = engine.stop(&id, STOP_GRACE).await;
        }
        if started.elapsed() > CONTAINER_STOP_WAIT {
            return Err(runtime(
                "the session is still ending (it may be committing its work): look at `agent show`",
            ));
        }
        tokio::time::sleep(POLL).await;
    }
    contained::remove(engine.as_ref(), slug)
        .await
        .map_err(runtime)?;
    contained::forget(&files.dir).map_err(|e| io_error("cannot clear the session", e))
}

pub async fn logs(context: &Context<'_>, slug: &str, tail: u32) -> Result<Output, ContractError> {
    context.store.load(slug)?;
    let files = Files::new(context.store.dir(), slug);
    // The log of the session is written at the end: until then, the engine has the output.
    if files
        .load()?
        .is_some_and(|s| s.container && s.finished_at.is_none())
    {
        let engine = context.engine()?;
        if let Some(id) = contained::running(engine.as_ref(), slug)
            .await
            .map_err(runtime)?
        {
            let lines = contained::logs(engine.as_ref(), &id, tail).await;
            return Ok(Output::AgentLogs {
                lines: lines.map_err(runtime)?,
            });
        }
    }
    let tail = tail as usize;
    let mut lines = VecDeque::new();
    for file in [files.old_log(), files.log()] {
        match read_bounded(&file, MAX_LOG_BYTES * 2) {
            Ok(bytes) => {
                for line in String::from_utf8_lossy(&bytes).lines() {
                    lines.push_back(line.to_string());
                    if lines.len() > tail {
                        lines.pop_front();
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(io_error("cannot read the log", e)),
        }
    }
    Ok(Output::AgentLogs {
        lines: lines.into(),
    })
}

/// The log of a session, rotated so that its end is always kept.
struct Log<'a> {
    files: &'a Files,
    file: Option<File>,
    bytes: u64,
}

impl<'a> Log<'a> {
    fn new(files: &'a Files) -> Self {
        Self {
            files,
            file: None,
            bytes: 0,
        }
    }

    fn line(&mut self, line: &str) {
        if self.bytes >= MAX_LOG_BYTES {
            self.file = None;
            let _ = fs::rename(self.files.log(), self.files.old_log());
            self.bytes = 0;
        }
        if self.file.is_none() {
            let mut options = OpenOptions::new();
            options.create(true).append(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            self.file = options.open(self.files.log()).ok();
        }
        // A log that cannot be written does not stop the session.
        if let Some(file) = &mut self.file {
            let _ = writeln!(file, "{line}");
            self.bytes += line.len() as u64 + 1;
        }
    }
}

/// What the session says it used. Anything unexpected is "unknown".
fn tokens(report: &[u8]) -> (Option<u64>, Option<u64>) {
    let value: Option<Value> = serde_json::from_slice(report).ok();
    let read = |name: &str| value.as_ref().and_then(|v| v.get(name)?.as_u64());
    (read("tokens_in"), read("tokens_out"))
}

/// The body of the supervisor process (`spillway-env agent supervise <slug>`).
pub async fn supervise(context: &Context<'_>, slug: &str) -> Result<(), ContractError> {
    // Its own session: the end of the caller's connection does not reach it. It fails only for
    // the leader of a group, which `agent.start` does not make it.
    #[cfg(unix)]
    let leader = rustix::process::setsid()
        .ok()
        .map(|pid| pid.as_raw_nonzero().get());
    #[cfg(not(unix))]
    let leader = None;
    WorkspaceNames::new(slug).map_err(|_| ContractError::invalid("invalid workspace slug"))?;
    let files = Files::new(context.store.dir(), slug);
    let mut session = files
        .load()?
        .filter(|s| s.finished_at.is_none())
        .ok_or_else(|| ContractError::invalid("no session to supervise"))?;
    let record = context.store.load(slug)?;
    session.supervisor = leader;
    files.save(&session)?;
    let mut log = Log::new(&files);
    let done = if session.container || session.sandbox {
        let done = run_isolated(context, &files, &session, &record, &mut log).await;
        if session.sandbox {
            end_processes(&session.marker, leader);
        }
        done
    } else {
        let done = run(context, &files, &session, &record, &mut log).await;
        end_processes(&session.marker, leader);
        done.map(|code| {
            let report = read_untrusted(&files.report(), MAX_REPORT_BYTES);
            (code, report.unwrap_or_default())
        })
    };
    let mut report = Vec::new();
    let done = done.map(|(code, said)| {
        report = said;
        code
    });
    let (code, outcome) = match done {
        Ok(code) => (
            code,
            match code {
                Some(0) => "done",
                Some(GAVE_UP) => "gave-up",
                Some(QUOTA) => "quota",
                _ => "error",
            },
        ),
        Err(why) => {
            log.line(&format!("spillway-env: {why}"));
            (None, "error")
        }
    };
    (session.tokens_in, session.tokens_out) = tokens(&report);
    session.exit_code = code;
    session.outcome = Some(outcome.into());
    session.finished_at = Some(now());
    files.save(&session)
}

/// The name its commits bear.
fn identity(context: &Context<'_>, session: &Session) -> Option<String> {
    context
        .settings
        .get(settings::OPERATOR)
        .map(|operator| format!("{operator} via Spillway Agent ({})", session.model))
}

/// The session in its container or its sandbox, then the commit of its work when it says it is done. What an
/// agent that did not finish leaves stays in the worktree, for the next attempt.
async fn run_isolated(
    context: &Context<'_>,
    files: &Files,
    session: &Session,
    record: &Record,
    log: &mut Log<'_>,
) -> Result<(Option<i32>, Vec<u8>), String> {
    let said = |e: ContractError| e.message;
    let isolation = isolation(context, record).await.map_err(said)?;
    let mode = match session.sandbox {
        true => Mode::Sandbox,
        false => Mode::Container,
    };
    let isolation = isolation
        .filter(|isolation| isolation.mode == mode)
        .ok_or("the project no longer isolates its agents this way: start again")?;
    let env = [
        (MARKER, session.marker.clone()),
        ("SPILLWAY_MODEL", session.model.clone()),
        ("SPILLWAY_AGENT_ROLE", session.role.clone()),
        ("SPILLWAY_AGENT_ATTEMPT", session.attempt.to_string()),
        ("SPILLWAY_WORKSPACE_SLUG", record.slug.clone()),
    ];
    let work = contained::Work {
        slug: &record.slug,
        project: &record.project,
        worktree: &session.worktree,
        dir: &files.dir,
        brief: &files.brief(),
        instructions: &files.instructions(),
        role: &session.role,
        model: &session.model,
        env: env.map(|(name, value)| (name.into(), value)).into(),
        limit: Duration::from_secs(session.timeout_seconds),
    };
    let mut each = |line: &str| log.line(line);
    let end = if session.sandbox {
        let ready = sandboxed::ready(context, &session.provider)
            .await
            .map_err(said)?;
        let marker = (MARKER, session.marker.as_str());
        sandboxed::run(context, ready, work, marker, &mut each).await?
    } else {
        let engine = context.engine_for_changes().map_err(said)?;
        let engine = engine.as_ref();
        let (provider, role) = (&session.provider, &session.role);
        let ready = contained::ready(context, engine, &isolation, provider, role)
            .await
            .map_err(said)?;
        contained::run(context, engine, ready, work, &mut each).await?
    };
    if end.code == Some(0) {
        let repo = project::resolve(&context.root, &record.project)
            .map_err(said)?
            .repo;
        let report: Option<Value> = serde_json::from_str(&end.report).ok();
        let message = report
            .as_ref()
            .and_then(|r| r.get("commit_message")?.as_str());
        let name = identity(context, session);
        let what = commit::Commit {
            repo: &repo,
            worktree: &session.worktree,
            message: message.unwrap_or_default(),
            name: name.as_deref(),
        };
        let git = Git::new(context.machine).map_err(said)?;
        let done = commit::everything(&git, &what)
            .await
            .map_err(|e| format!("the work of the agent is not committed: {}", e.message))?;
        for path in done.left_out {
            log.line(&format!(
                "spillway-env: not committed, a Git repository of its own: {}",
                clean_text(&path.to_string_lossy(), 200)
            ));
        }
        log.line(&match done.commit {
            Some(commit) => format!("spillway-env: committed {commit}"),
            None => "spillway-env: nothing to commit".into(),
        });
    }
    Ok((end.code, end.report.into_bytes()))
}

async fn run(
    context: &Context<'_>,
    files: &Files,
    session: &Session,
    record: &Record,
    log: &mut Log<'_>,
) -> Result<Option<i32>, String> {
    let providers =
        provider::load(context.machine, context.settings.kind).map_err(|e| e.message.clone())?;
    let command = &providers
        .get(&session.provider)
        .ok_or("the provider is no longer configured")?
        .command;
    let program = provider::program(context.machine, &command[0])
        .ok_or("the program of the provider is not there")?;
    let told = files.instructions();
    // Under the state folder, whose path is this account's.
    let place = told
        .to_str()
        .ok_or("the path of the instructions is not UTF-8")?;
    let args = provider::arguments(&command[1..], &session.model, &session.role, place);
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    let attempt = session.attempt.to_string();
    let report = files.report().display().to_string();
    let identity = identity(context, session);
    let mut env = vec![
        (MARKER, session.marker.as_str()),
        ("SPILLWAY_MODEL", &session.model),
        ("SPILLWAY_AGENT_ROLE", &session.role),
        ("SPILLWAY_AGENT_ATTEMPT", &attempt),
        ("SPILLWAY_AGENT_REPORT", &report),
        ("SPILLWAY_WORKSPACE_SLUG", &record.slug),
    ];
    if let Some(name) = &identity {
        env.push(("GIT_AUTHOR_NAME", name));
        env.push(("GIT_COMMITTER_NAME", name));
    }
    let input = contained::input(command, &told, &files.brief())?;
    let given = files.dir.join("input");
    let input = write_atomically(&given, input.as_bytes(), 0o600)
        .and_then(|()| File::open(&given))
        .map_err(|e| format!("cannot give the brief: {e}"))?;
    let spec = Spec {
        program: &program,
        args: &args,
        cwd: &session.worktree,
        env: &env,
        limit: Duration::from_secs(session.timeout_seconds),
    };
    exec::stream_from(context.machine, &spec, Stdio::from(input), &mut |line| {
        log.line(line);
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_keeps_its_end_within_two_files() {
        let dir = tempfile::tempdir().unwrap();
        let files = Files::new(dir.path(), "demo");
        create_private_dir(&files.dir).unwrap();
        let mut log = Log::new(&files);
        let long = "x".repeat(4000);
        for _ in 0..2000 {
            log.line(&long);
        }
        log.line("last");
        for file in [files.log(), files.old_log()] {
            assert!(fs::metadata(file).unwrap().len() <= MAX_LOG_BYTES + 4001);
        }
        assert!(fs::read_to_string(files.log()).unwrap().ends_with("last\n"));
    }

    #[test]
    fn a_report_that_is_not_as_expected_is_unknown() {
        assert_eq!(tokens(b""), (None, None));
        for text in ["", "[]", r#"{"tokens_in":-1,"tokens_out":"3"}"#] {
            assert_eq!(tokens(text.as_bytes()), (None, None), "{text}");
        }
        let report = br#"{"tokens_in":10,"tokens_out":2}"#;
        assert_eq!(tokens(report), (Some(10), Some(2)));
    }
}
