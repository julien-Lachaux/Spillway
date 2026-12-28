//! An agent session in a container (`agents.isolation = "container"`,
//! `specs/spec-hostile-agent.md`, step 2): what the environment must have for it, what the
//! container is given, and its end. The work is committed once nothing of the agent runs any more.
//!
//! The container is given files of the session folder, never the files they come from: the engine
//! may have to relabel what it mounts, and the operator may change them meanwhile.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use spillway_common::envelope::{ContractError, ErrorCode};
use spillway_common::environment::Kind;
use spillway_engine::agent::{self, Agent, Input, Purpose};
use spillway_engine::gateway::Gateway;
use spillway_engine::{
    ContainerEngine, ContainerId, ContainerState, EngineError, ExitOutcome, ImageRef, LogQuery,
    PullPolicy, ResourceLimits, WorkspaceNames,
};
use spillway_project::definition::agent_settings;

use super::provider::{self, Contained, Provider};
use super::store::{create_private_dir, write_atomically};
use super::{engine_error, project, Context};
use crate::egress::Domains;
use crate::machine::{read_bounded, Machine};
use crate::projects::{self, Mode};
use crate::settings::{self, Settings};

const REMOTE_LIST: &str = "etc/spillway/egress.toml";
const LOCAL_LIST: &str = ".config/spillway/egress.toml";
const MAX_LIST_BYTES: u64 = 64 * 1024;
const MAX_KEY_BYTES: u64 = 16 * 1024;

/// The system libraries that the gateway's program needs, and nothing else.
const GATEWAY_IMAGE: &str = "gcr.io/distroless/cc-debian13@sha256:\
                             d3060f1f46d2e4b2e11b5dfc1244df4402ec9f3e3cc2ecca5eae6bd1ee76890a";
const CPUS: &str = "2";
const MEMORY: &str = "4g";
const PIDS: &str = "512";

/// In the folder of the session.
const GIVEN: &str = "given";
pub(super) const PROGRAM: &str = "/agent";
pub(super) const BRIEF: &str = "/spillway/brief";
pub(super) const INSTRUCTIONS: &str = "/spillway/instructions.md";
pub(super) const KEY: &str = "/spillway/key";
pub(super) const REPORT: &str = "/tmp/spillway-report.json";
/// What the last line of the container begins with.
pub(super) const REPORT_MARK: &str = "spillway-report: ";
/// Runs `$2...`, the variable `$1` holding the key: a key is in no argument and in nothing the
/// engine shows. Ends with the program's status, after its report, written at once: an engine may
/// keep the pieces of a line apart.
const WRAPPER: &str = r#"name=$1; shift
if [ -n "$name" ]; then export "$name=$(cat /spillway/key)"; fi
"$@" < /spillway/brief &
child=$!
trap 'kill "$child" 2>/dev/null' TERM
wait "$child"
status=$?
report=$(head -c 4000 "$SPILLWAY_AGENT_REPORT" 2>/dev/null | tr -d '\n\r')
printf '\nspillway-report: %s\n' "$report"
exit "$status""#;

const LOG_TAIL: u32 = 5000;
const GATEWAY_LOG_TAIL: u32 = 200;
/// Different refusals of a gateway that are kept.
pub(super) const MAX_REFUSALS: usize = 200;

pub(super) fn not_configured(why: impl Into<String>) -> ContractError {
    ContractError::new(ErrorCode::NotConfigured, why)
}

/// The definition that decides: the mode it asks for, and its text.
pub struct Isolation {
    pub mode: Mode,
    definition: String,
}

impl Isolation {
    pub fn new(mode: Mode, definition: String) -> Self {
        Self { mode, definition }
    }

    fn image(&self, role: &str) -> Result<ImageRef, ContractError> {
        let settings = agent_settings(&self.definition).map_err(|_| {
            not_configured("no agent is started: the project definition is not valid")
        })?;
        let image = settings.image_for(role).ok_or_else(|| {
            not_configured(format!(
                "no agent is started: the project declares no image for {role} (agents.image)"
            ))
        })?;
        ImageRef::new(image).map_err(engine_error)
    }
}

/// What the operator set for the isolated agents of a provider, checked: the same in a container and
/// in a sandbox.
pub(super) struct Provided {
    provider: Provider,
    contained: Contained,
    pub program: PathBuf,
    pub key: Option<Vec<u8>>,
    /// The list of domain names of the gateway.
    pub list: String,
    pub resources: ResourceLimits,
}

impl Provided {
    /// The wrapper, and the command of the provider.
    pub fn argv(&self, model: &str, role: &str) -> Vec<String> {
        let variable = match self.key {
            Some(_) => self.contained.key.clone().unwrap_or_default(),
            None => String::new(),
        };
        let mut argv: Vec<String> = ["/bin/sh", "-c", WRAPPER, "spillway"]
            .map(str::to_string)
            .to_vec();
        argv.push(variable);
        argv.extend(provider::arguments(
            &self.contained.command,
            self.provider.model(model),
            role,
            INSTRUCTIONS,
        ));
        argv
    }

    /// What the program reads on its standard input.
    pub fn input(&self, work: &Work<'_>) -> Result<String, String> {
        input(&self.contained.command, work.instructions, work.brief)
    }
}

pub(super) fn input(command: &[String], told: &Path, brief: &Path) -> Result<String, String> {
    let read = |path: &Path, what: &str| {
        fs::read_to_string(path).map_err(|e| format!("cannot read the {what}: {e}"))
    };
    let (told, brief) = (read(told, "instructions")?, read(brief, "brief")?);
    Ok(provider::input(command, &told, &brief))
}

pub(super) fn provided(
    context: &Context<'_>,
    provider_name: &str,
) -> Result<Provided, ContractError> {
    let machine = context.machine;
    let (provider, contained) = provider::load(machine, context.settings.kind)?
        .remove(provider_name)
        .and_then(|mut p| p.container.take().map(|c| (p, c)))
        .ok_or_else(|| {
            not_configured(format!(
                "the project isolates its agents, and this environment does not say how \
                 {provider_name} runs in a container or a sandbox \
                 (providers.toml, [providers.{provider_name}.container])"
            ))
        })?;
    let program = program(machine, &context.root, &contained.program)?;
    let key =
        match &contained.key_file {
            Some(file) => Some(read_bounded(file, MAX_KEY_BYTES).map_err(|e| {
                not_configured(format!("cannot read the key of {provider_name}: {e}"))
            })?),
            None => None,
        };
    Ok(Provided {
        provider,
        contained,
        program,
        key,
        list: list(machine, context.settings.kind)?,
        resources: resources(&context.settings)?,
    })
}

/// What the container of an agent, or of a test run of this environment, may use at most.
pub(super) fn resources(settings: &Settings) -> Result<ResourceLimits, ContractError> {
    let get = |key: &str, default: &'static str| settings.get(key).unwrap_or(default);
    project::resources([
        get(settings::AGENT_CPUS, CPUS),
        get(settings::AGENT_MEMORY, MEMORY),
        get(settings::AGENT_PIDS, PIDS),
    ])
}

/// Everything a session needs, checked: nothing is missing that only the operator can add.
pub struct Ready {
    image: ImageRef,
    gateway_image: ImageRef,
    provided: Provided,
}

/// `role` in a container of this environment, or what the operator has to do first.
pub(super) async fn ready(
    context: &Context<'_>,
    engine: &dyn ContainerEngine,
    isolation: &Isolation,
    provider_name: &str,
    role: &str,
) -> Result<Ready, ContractError> {
    let image = isolation.image(role)?;
    let provided = provided(context, provider_name)?;
    let gateway_image = gateway_image(&context.settings)?;
    present(engine, [&image, &gateway_image]).await?;
    Ok(Ready {
        image,
        gateway_image,
        provided,
    })
}

/// The image that gives `spillway-env` its system libraries.
pub fn gateway_image(settings: &Settings) -> Result<ImageRef, ContractError> {
    let image = settings
        .get(settings::GATEWAY_IMAGE)
        .unwrap_or(GATEWAY_IMAGE);
    ImageRef::new(image).map_err(engine_error)
}

/// Every image is on the environment. None is ever pulled: which ones run here is the operator's
/// choice.
pub async fn present<'a>(
    engine: &dyn ContainerEngine,
    images: impl IntoIterator<Item = &'a ImageRef>,
) -> Result<(), ContractError> {
    for image in images {
        match engine.ensure_image(image, PullPolicy::Never).await {
            Err(EngineError::NotFound(_)) => {
                return Err(not_configured(format!(
                    "the image {} is not on this environment: the operator pulls it with the \
                     container engine, under this account",
                    image.as_str()
                )))
            }
            found => found.map_err(engine_error)?,
        };
    }
    Ok(())
}

/// Copy this very program in `folder`, even when an update has just replaced its file.
pub fn copy_this_program(folder: &Path) -> io::Result<PathBuf> {
    let running = match cfg!(target_os = "linux") {
        true => PathBuf::from("/proc/self/exe"),
        false => std::env::current_exe()?,
    };
    let path = folder.join("spillway-env");
    // Beside it, then in its place: a container may still run the earlier one.
    let new = folder.join("spillway-env.new");
    fs::copy(running, &new)?;
    #[cfg(unix)]
    fs::set_permissions(&new, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    fs::rename(&new, &path)?;
    Ok(path)
}

/// Beside the settings: on a remote environment, in a folder of root.
pub fn list_path(machine: &Machine, kind: Kind) -> Option<PathBuf> {
    match kind {
        Kind::Remote => Some(machine.path(REMOTE_LIST)),
        Kind::Local => machine.in_home(LOCAL_LIST),
    }
}

/// The operator's list of domain names, valid. Without the file, nothing is reachable.
pub fn list(machine: &Machine, kind: Kind) -> Result<String, ContractError> {
    let Some(path) = list_path(machine, kind) else {
        return Ok(String::new());
    };
    let wrong = |why: &str| not_configured(format!("cannot use {}: {why}", path.display()));
    let bytes = match read_bounded(&path, MAX_LIST_BYTES) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        Err(e) => return Err(wrong(&e.to_string())),
    };
    let text = String::from_utf8(bytes).map_err(|_| wrong("not UTF-8"))?;
    Domains::parse(&text).map_err(|why| wrong(&why))?;
    Ok(text)
}

/// The program to mount: a file, or the folder of the program and nothing wider. The agent reads
/// all of it, and the engine may relabel all of it.
fn program(machine: &Machine, root: &Path, wanted: &Path) -> Result<PathBuf, ContractError> {
    let refused = |why: &str| {
        not_configured(format!(
            "the program of the provider in a container ({}) {why}",
            wanted.display()
        ))
    };
    if !wanted.is_absolute() {
        return Err(refused("is not an absolute path"));
    }
    // Links are followed: what counts is what is mounted.
    let found = fs::canonicalize(wanted).map_err(|_| refused("is not there"))?;
    if found.is_file() {
        return Ok(found);
    }
    if projects::holds_more(machine, root, &found) {
        return Err(refused(
            "holds more than a program: name the folder of the program itself",
        ));
    }
    Ok(found)
}

/// What the container of one session is given.
pub struct Work<'a> {
    pub slug: &'a str,
    pub project: &'a str,
    pub worktree: &'a Path,
    /// The files of the session; the brief is there.
    pub dir: &'a Path,
    pub brief: &'a Path,
    pub instructions: &'a Path,
    pub role: &'a str,
    pub model: &'a str,
    pub env: BTreeMap<String, String>,
    pub limit: Duration,
}

impl Work<'_> {
    pub(super) fn told(&self) -> Result<Vec<u8>, String> {
        fs::read(self.instructions).map_err(|e| format!("cannot read the instructions: {e}"))
    }
}

/// How a session ended.
pub struct End {
    /// `None`: stopped, over its time or its memory.
    pub code: Option<i32>,
    /// What it reports: untrusted, and may be anything.
    pub report: String,
}

pub(super) fn names(slug: &str) -> Result<WorkspaceNames, String> {
    WorkspaceNames::new(slug).map_err(|e| e.to_string())
}

/// The container of the agent, when it is there: whether it runs.
pub async fn running(
    engine: &dyn ContainerEngine,
    slug: &str,
) -> Result<Option<ContainerId>, String> {
    let found = agent::find(engine, Purpose::Agent, &names(slug)?).await;
    Ok(found
        .map_err(|e| e.to_string())?
        .filter(|c| c.state == ContainerState::Running)
        .map(|c| c.id))
}

pub async fn remove(engine: &dyn ContainerEngine, slug: &str) -> Result<(), String> {
    agent::remove(engine, Purpose::Agent, &names(slug)?)
        .await
        .map_err(|e| e.to_string())
}

/// The last lines of a running agent.
pub async fn logs(
    engine: &dyn ContainerEngine,
    id: &ContainerId,
    tail: u32,
) -> Result<Vec<String>, String> {
    let lines = engine.logs(id, &LogQuery::tail(tail)).await;
    let lines = lines.map_err(|e| e.to_string())?;
    Ok(lines.into_iter().map(|l| l.text).collect())
}

/// Delete what a container was given, the key among it.
pub fn forget(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir.join(GIVEN)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Files of the session folder that an isolated agent reads, removed when dropped.
pub(super) struct Given<'a> {
    dir: &'a Path,
    folder: PathBuf,
}

impl<'a> Given<'a> {
    pub fn new(dir: &'a Path) -> io::Result<Self> {
        forget(dir)?;
        let given = Self {
            dir,
            folder: dir.join(GIVEN),
        };
        create_private_dir(&given.folder)?;
        Ok(given)
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn file(&self, name: &str, content: &[u8], mode: u32) -> io::Result<PathBuf> {
        let path = self.folder.join(name);
        write_atomically(&path, content, mode)?;
        Ok(path)
    }
}

impl Drop for Given<'_> {
    fn drop(&mut self) {
        let _ = forget(self.dir);
    }
}

/// Run the agent to its end, give its output to `each` line by line, and remove its container. An
/// error: it could not run, or something of it may still be there.
pub(super) async fn run(
    context: &Context<'_>,
    engine: &dyn ContainerEngine,
    ready: Ready,
    work: Work<'_>,
    each: &mut dyn FnMut(&str),
) -> Result<End, String> {
    let workspace = names(work.slug)?;
    let unwritten = |e: io::Error| format!("cannot write what the container reads: {e}");
    let provided = ready.provided;
    let given = Given::new(work.dir).map_err(unwritten)?;
    // The gateway has a user of its own.
    let list = given
        .file("egress.toml", provided.list.as_bytes(), 0o644)
        .map_err(unwritten)?;
    let gateway = copy_this_program(&given.folder).map_err(unwritten)?;
    let input = provided.input(&work)?;
    let brief = given
        .file("brief", input.as_bytes(), 0o600)
        .map_err(unwritten)?;
    let told = work.told()?;
    let told = given
        .file("instructions.md", &told, 0o600)
        .map_err(unwritten)?;
    let key = match &provided.key {
        Some(key) => Some(given.file("key", key, 0o600).map_err(unwritten)?),
        None => None,
    };
    let mut inputs = vec![
        Input {
            source: &provided.program,
            target: PROGRAM,
        },
        Input {
            source: &brief,
            target: BRIEF,
        },
        Input {
            source: &told,
            target: INSTRUCTIONS,
        },
    ];
    inputs.extend(key.as_ref().map(|source| Input {
        source,
        target: KEY,
    }));

    let mut env = work.env;
    env.insert("SPILLWAY_AGENT_REPORT".into(), REPORT.into());
    let environment = context.settings.get(settings::ENV_NAME).unwrap_or("local");
    let plan = agent::plan(Agent {
        purpose: Purpose::Agent,
        workspace: &workspace,
        environment,
        project: work.project,
        worktree: work.worktree,
        image: ready.image,
        argv: provided.argv(work.model, work.role),
        env,
        inputs: &inputs,
        home: None,
        resources: provided.resources,
        gateway: Gateway {
            image: ready.gateway_image,
            program: &gateway,
            rules: &list,
        },
    })
    .map_err(|e| e.to_string())?;

    let id = agent::start(engine, Purpose::Agent, &workspace, &plan)
        .await
        .map_err(|e| e.to_string())?;
    let ended = engine.wait(&id, Some(work.limit)).await;
    let mut report = String::new();
    match engine.logs(&id, &LogQuery::tail(LOG_TAIL)).await {
        Ok(lines) => {
            let mut lines: Vec<String> = lines.into_iter().map(|l| l.text).collect();
            if let Some(last) = lines
                .last()
                .and_then(|l| l.strip_prefix(REPORT_MARK.trim_end()))
            {
                report = last.trim().to_string();
                lines.pop();
                lines.pop_if(|l| l.is_empty());
            }
            lines.iter().for_each(|line| each(line));
        }
        Err(e) => each(&format!(
            "spillway-env: the output of the agent is lost: {e}"
        )),
    }
    refusals(engine, Purpose::Agent, &workspace, each).await;
    // Whatever happened, nothing of it goes on.
    agent::remove(engine, Purpose::Agent, &workspace)
        .await
        .map_err(|e| format!("the container of the agent may still be there: {e}"))?;
    let code = match ended.map_err(|e| e.to_string())? {
        ExitOutcome::Exited(code) => Some(code),
        ExitOutcome::TimedOut => {
            each(&format!(
                "spillway-env: still running after {} s: stopped",
                work.limit.as_secs()
            ));
            None
        }
        ExitOutcome::Killed => None,
        ExitOutcome::OomKilled => {
            each("spillway-env: the agent went over the memory of its container");
            None
        }
    };
    Ok(End { code, report })
}

/// What the gateway refused, at the end of the log of the session: the operator reads there which
/// domain is missing.
pub(super) async fn refusals(
    engine: &dyn ContainerEngine,
    purpose: Purpose,
    workspace: &WorkspaceNames,
    each: &mut dyn FnMut(&str),
) {
    let Ok(Some(gateway)) = agent::find_gateway(engine, purpose, workspace).await else {
        return;
    };
    let tail = LogQuery::tail(GATEWAY_LOG_TAIL);
    let lines = engine.logs(&gateway.id, &tail);
    let mut seen: Vec<String> = Vec::new();
    for line in lines.await.unwrap_or_default() {
        if line.text.starts_with("gateway: refused") && !seen.contains(&line.text) {
            each(&line.text);
            seen.push(line.text);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    /// The wrapper as a container runs it, its fixed paths moved to a folder.
    fn wrapped(key: Option<&str>, script: &str) -> (Option<i32>, String) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("brief"), "do it").unwrap();
        if let Some(key) = key {
            fs::write(dir.path().join("key"), format!("{key}\n")).unwrap();
        }
        let text = WRAPPER.replace("/spillway/", &format!("{}/", dir.path().display()));
        let done = Command::new("/bin/sh")
            .args(["-c", &text, "spillway"])
            .arg(if key.is_some() { "DEMO_KEY" } else { "" })
            .args(["/bin/sh", "-c", script, "agent", "a b"])
            .env("SPILLWAY_AGENT_REPORT", dir.path().join("report"))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        (done.status.code(), String::from_utf8(done.stdout).unwrap())
    }

    #[test]
    fn the_wrapper_gives_the_key_and_the_brief_and_ends_with_the_report() {
        let script = "printf '%s|%s|' \"$DEMO_KEY\" \"$1\"; cat; \
                      printf '{\"tokens_in\":\\n1}' > \"$SPILLWAY_AGENT_REPORT\"; exit 3";
        let (code, out) = wrapped(Some("s3cret"), script);
        assert_eq!(code, Some(3));
        assert_eq!(
            out,
            "s3cret|a b|do it\nspillway-report: {\"tokens_in\":1}\n"
        );
        let (code, out) = wrapped(None, "printf '%s' \"${DEMO_KEY-none}\"");
        assert_eq!((code, out.as_str()), (Some(0), "none\nspillway-report: \n"));
    }

    #[test]
    fn a_program_is_never_a_folder_that_holds_more() {
        let machine = Machine::current();
        let root = tempfile::tempdir().unwrap();
        let allowed = tempfile::tempdir().unwrap();
        assert!(program(&machine, root.path(), allowed.path()).is_ok());
        assert!(program(&machine, root.path(), Path::new("/bin/sh")).is_ok());
        let link = allowed.path().join("link");
        std::os::unix::fs::symlink("/", &link).unwrap();
        for wide in [
            Path::new("/"),
            Path::new("/etc"),
            Path::new("/usr"),
            Path::new("bin/sh"),
            Path::new("/not/there"),
            root.path(),
            root.path().parent().unwrap(),
            &link,
        ] {
            assert!(program(&machine, root.path(), wide).is_err(), "{wide:?}");
        }
    }
}
