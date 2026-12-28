//! An agent session in a sandbox (`agents.isolation = "sandbox"`, `specs/spec-sandbox-mode.md`):
//! the same promises, files and paths as in a container ([`super::contained`]), with the programs
//! of the environment in the place of an image. Nothing here knows which tool confines.
//!
//! The sandbox has no network. The gateway is outside, in a sandbox of its own that has one and
//! sees nothing of the environment; they share a folder with a Unix socket.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::time::Duration;

use spillway_common::envelope::ContractError;
use spillway_engine::{agent, gateway, Mount as EngineMount};
use tokio::sync::Notify;

use super::contained::{self, not_configured, End, Given, Provided, Work, REPORT, REPORT_MARK};
use super::exec::{self, Spec};
use super::store::create_private_dir;
use super::Context;
use crate::machine::Machine;
use crate::sandbox::{sandbox, Confined, Mount, Sandbox, Tools};

const HOME: &str = "/home/agent";
/// In the sandbox: this program, and the folder of the socket.
const SELF: &str = "/spillway/spillway-env";
const GATEWAY: &str = "/spillway/gateway";
const SOCKET: &str = "/spillway/gateway/socket";
const RULES: &str = "/spillway/egress.toml";
/// The loopback of the sandbox (`spillway-env confined`).
const PROXY: &str = "127.0.0.1";
const GATEWAY_START: Duration = Duration::from_secs(20);

const HOSTS: &str = "127.0.0.1 localhost sandbox\n::1 localhost\n";
const LOOKUPS: &str = "passwd: files\ngroup: files\nhosts: files\n";

/// Everything a session needs, checked.
pub struct Ready {
    provided: Provided,
    tools: Tools,
}

/// A sandbox of this environment for `provider_name`, or what the operator has to do first. An
/// empty one is tried, its limits included.
pub async fn ready(context: &Context<'_>, provider_name: &str) -> Result<Ready, ContractError> {
    let provided = contained::provided(context, provider_name)?;
    let tools = Tools::load(context.machine, context.settings.kind, &context.root)
        .map_err(not_configured)?;
    sandbox(context.machine)
        .check()
        .await
        .map_err(|why| not_configured(format!("the sandbox does not work: {why}")))?;
    Ok(Ready { provided, tools })
}

/// A program in a sandbox, to its end.
async fn confine(
    machine: &Machine,
    confined: &Confined<'_>,
    env: &[(&str, &str)],
    limit: Duration,
    each: &mut dyn FnMut(&str),
) -> Result<Option<i32>, String> {
    let launch = sandbox(machine).launch(confined).await?;
    let args: Vec<&OsStr> = launch.args.iter().map(OsString::as_os_str).collect();
    let spec = Spec {
        program: &launch.program,
        args: &args,
        cwd: Path::new("/"),
        env,
        limit,
    };
    exec::stream_from(machine, &spec, launch.input.into(), each).await
}

/// The account of the agent, alone: the environment's list of accounts stays outside.
fn account() -> (String, String) {
    let (user, group) = (
        rustix::process::getuid().as_raw(),
        rustix::process::getgid().as_raw(),
    );
    (
        format!("agent:x:{user}:{group}::{HOME}:/bin/sh\n"),
        format!("agent:x:{group}:\n"),
    )
}

/// The worktree and its `.git` file, with the checks of the containers.
fn worktree(path: &Path) -> Result<Vec<Mount>, String> {
    let mounts = agent::worktree_mounts(path, false).map_err(|e| e.to_string())?;
    let mounts = mounts.into_iter().map(|mount| match mount {
        EngineMount::Bind {
            source,
            target,
            read_only,
        } => Ok(Mount {
            source: source.into(),
            target: target.into(),
            writable: !read_only,
        }),
        _ => Err("the worktree cannot be given to a sandbox".to_string()),
    });
    mounts.collect()
}

/// The output of the agent without its report, which the wrapper prints in the end.
#[derive(Default)]
struct Output {
    report: Option<String>,
    blank: bool,
}

impl Output {
    fn line(&mut self, line: &str, each: &mut dyn FnMut(&str)) {
        // What the agent wrote may go on after it, from the other stream: the last one counts.
        if let Some(report) = line.strip_prefix(REPORT_MARK.trim_end()) {
            if let Some(earlier) = self.report.replace(report.trim().into()) {
                each(&format!("{REPORT_MARK}{earlier}"));
            }
            self.blank = false;
            return;
        }
        // The one before the report is the wrapper's.
        if std::mem::take(&mut self.blank) {
            each("");
        }
        match line.is_empty() {
            true => self.blank = true,
            false => each(line),
        }
    }
}

/// Run the agent to its end, giving its output to `each` as it comes. Once this returns a status,
/// nothing of the agent runs any more. The end of this process ends the sandbox too.
///
/// `marker` is the variable that finds the processes of the session again.
pub async fn run(
    context: &Context<'_>,
    ready: Ready,
    work: Work<'_>,
    marker: (&str, &str),
    each: &mut dyn FnMut(&str),
) -> Result<End, String> {
    let machine = context.machine;
    let Ready { provided, tools } = ready;
    let unwritten = |e: std::io::Error| format!("cannot write what the sandbox reads: {e}");
    let given = Given::new(work.dir).map_err(unwritten)?;
    let file = |name: &str, content: &[u8]| given.file(name, content, 0o600).map_err(unwritten);

    let program = contained::copy_this_program(given.folder()).map_err(unwritten)?;
    let shared = given.folder().join("gateway");
    create_private_dir(&shared).map_err(unwritten)?;
    let this = Mount::read_only(&program, SELF);

    let gateway_mounts = [
        this.clone(),
        Mount::read_only(file("egress.toml", provided.list.as_bytes())?, RULES),
        Mount {
            source: shared.clone(),
            target: GATEWAY.into(),
            writable: true,
        },
    ];
    let gateway_argv = [SELF, "egress", RULES, SOCKET].map(str::to_string);
    let nothing = BTreeMap::new();
    let gateway = Confined {
        mounts: &gateway_mounts,
        memory: &[],
        workdir: Path::new("/"),
        env: &nothing,
        argv: &gateway_argv,
        network: true,
        limits: gateway::limits().map_err(|e| e.to_string())?,
    };

    let mut mounts = worktree(work.worktree)?;
    mounts.push(this);
    mounts.push(Mount::read_only(shared, GATEWAY));
    mounts.push(Mount::read_only(&provided.program, contained::PROGRAM));
    let input = provided.input(&work)?;
    for (name, content, target) in [
        ("brief", input.as_bytes(), contained::BRIEF),
        ("instructions.md", &work.told()?, contained::INSTRUCTIONS),
    ] {
        mounts.push(Mount::read_only(file(name, content)?, target));
    }
    if let Some(key) = &provided.key {
        mounts.push(Mount::read_only(file("key", key)?, contained::KEY));
    }
    let (user, group) = account();
    for (name, content) in [
        ("passwd", user.as_str()),
        ("group", group.as_str()),
        ("hosts", HOSTS),
        ("nsswitch.conf", LOOKUPS),
    ] {
        let source = file(name, content.as_bytes())?;
        mounts.push(Mount::read_only(source, Path::new("/etc").join(name)));
    }
    mounts.extend(tools.mounts);

    let mut argv = [SELF, "confined", SOCKET].map(str::to_string).to_vec();
    argv.extend(provided.argv(work.model, work.role));
    let mut env = tools.env;
    env.extend(work.env);
    env.insert("HOME".into(), HOME.into());
    env.insert("PATH".into(), tools.path);
    env.insert("SPILLWAY_AGENT_REPORT".into(), REPORT.into());
    for (name, value) in gateway::variables(PROXY) {
        env.insert(name.into(), value);
    }
    let agent = Confined {
        mounts: &mounts,
        memory: &["/tmp", HOME],
        workdir: Path::new(agent::WORKTREE_DIR),
        env: &env,
        argv: &argv,
        network: false,
        limits: provided.resources,
    };

    // The gateway's words that are for the operator, and its first one.
    let (said, listens) = (RefCell::new(Vec::<String>::new()), Notify::new());
    let mut hear = |line: &str| {
        let mut said = said.borrow_mut();
        if line == gateway::READY {
            listens.notify_one();
        } else if said.len() < contained::MAX_REFUSALS && !said.iter().any(|l| l == line) {
            said.push(line.into());
        }
    };
    // It ends when it is dropped, with this function.
    let never = work.limit + 2 * GATEWAY_START;
    let marker = [marker];
    let gateway = confine(machine, &gateway, &marker, never, &mut hear);
    tokio::pin!(gateway);
    let gone = || {
        let said = said.borrow();
        let last = said.last().map_or("it said nothing", String::as_str);
        format!("the gateway stopped: {last}")
    };
    tokio::select! {
        _ = &mut gateway => return Err(gone()),
        heard = tokio::time::timeout(GATEWAY_START, listens.notified()) => {
            heard.map_err(|_| "the gateway is not ready".to_string())?;
        }
    }

    let mut output = Output::default();
    let mut log = |line: &str| output.line(line, each);
    let ended = tokio::select! {
        _ = &mut gateway => Err(gone()),
        ended = confine(machine, &agent, &marker, work.limit, &mut log) => ended,
    };
    for refusal in said
        .borrow()
        .iter()
        .filter(|l| l.starts_with("gateway: refused"))
    {
        each(refusal);
    }
    Ok(End {
        code: ended?,
        report: output.report.unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn read(lines: &[&str]) -> (Vec<String>, String) {
        let (mut output, mut logged) = (Output::default(), Vec::new());
        for line in lines {
            output.line(line, &mut |l| logged.push(l.to_string()));
        }
        (logged, output.report.unwrap_or_default())
    }

    #[test]
    fn the_last_report_is_not_in_the_log() {
        let (log, report) = read(&["a", "", "b", "", "spillway-report: {}"]);
        assert_eq!((log.join("|").as_str(), report.as_str()), ("a||b", "{}"));
        let (log, report) = read(&["spillway-report: 1", "a", "spillway-report: 2", "late"]);
        assert_eq!(log, ["a", "spillway-report: 1", "late"]);
        assert_eq!(report, "2");
        assert_eq!(read(&["", "spillway-report:"]), (vec![], String::new()));
    }

    #[test]
    fn only_a_linked_worktree_is_given() {
        let dir = tempfile::tempdir().unwrap();
        assert!(worktree(dir.path()).is_err());
        fs::write(dir.path().join(".git"), "gitdir: /elsewhere\n").unwrap();
        let mounts = worktree(dir.path()).unwrap();
        let seen: Vec<_> = mounts
            .iter()
            .map(|m| (m.target.to_str().unwrap(), m.writable))
            .collect();
        assert_eq!(seen, [("/workspace", true), ("/workspace/.git", false)]);
    }
}
