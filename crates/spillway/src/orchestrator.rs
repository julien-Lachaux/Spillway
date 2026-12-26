//! `spillway orchestrator`: give a project to an orchestrator. A project is managed by one
//! orchestrator at a time, and only the client sees them all, so it checks every other one
//! before it assigns.

use std::ffi::OsString;
use std::process::ExitCode;

use serde::Deserialize;
use serde_json::{json, Map, Value};
use spillway_common::envelope::ErrorCode;
use spillway_common::environment::Role;
use spillway_routing::{is_project_id, plain, LoadError};

use crate::client::{self, Environment, Problem};
use crate::env::{
    actor, failed, find, finish, of, operator_only, printed, table, usage, Failure, Line,
};
use crate::environments::{self, Entry, LOCAL};

const HELP: &str = "\
spillway orchestrator: the projects the orchestrators manage

Usage: spillway orchestrator <command> [options]

Commands:
  assign <project> <env>...
              the orchestrator starts managing the project; its tasks run on the
              environments given, in this order
  stop <project>
              its waiting tasks are no longer given out and its rules no longer start;
              the other projects go on
  start <project>
              the orchestrator works on it again
  configure <orchestrator> [<env>...]
              copy to a remote orchestrator the matrix, without the other projects, and
              the environments given with their host keys; prints the line that authorizes
              its key on each of them, for its projects only. Without environments, those
              it already has are kept
  status      the projects each orchestrator manages; changes nothing

Options of status:
  --orchestrator <env>   only that one (default: every known environment)
  --json                 for tools

Options of stop and start:
  --orchestrator <env>   the environment the orchestrator runs on (default: local)
  --stop-tasks           (stop) also stop the tasks at work: they wait again. Without it,
                         a project with tasks at work is not stopped

Options of configure:
  --projects <a,b>       projects it will manage, besides those it manages now
  --shared-agents        accept a machine that also has the role dev: its agents can then
                         read the key and use it on every environment that authorizes it

Options of assign:
  --orchestrator <env>   the environment the orchestrator runs on (default: local)
  --max-attempts <n>     attempts per task, 1 to 100 (default: 6)
  --session-timeout <s>  seconds an agent session may run, 60 to 86400 (default: 7200)

Every other known environment is asked first: a project that one of them manages, or
that cannot be checked, is not assigned. To change orchestrator, use 'spillway task move'.

status lists an unreachable environment as such and still succeeds, unless it is the one
named with --orchestrator.
";

const ASSIGN_OPTIONS: [&str; 2] = ["--max-attempts", "--session-timeout"];
const PROJECTS: &str = "--projects";

/// The options of one command that the other command lines do not have.
pub struct Options(Vec<(&'static str, String)>);

impl Options {
    /// Take the options `names`, each with its value, out of `args`. The second result is what
    /// is left, for the common parser.
    pub fn take(
        mut args: impl Iterator<Item = OsString>,
        names: &[&'static str],
    ) -> (Result<Self, Failure>, Vec<OsString>) {
        let mut taken = Vec::new();
        let mut rest = Vec::new();
        let mut wrong = None;
        while let Some(arg) = args.next() {
            let Some(name) = names.iter().find(|n| arg.to_str() == Some(**n)) else {
                rest.push(arg);
                continue;
            };
            match args.next().map(OsString::into_string) {
                Some(Ok(value)) if taken.iter().all(|(n, _)| n != name) => {
                    taken.push((*name, value))
                }
                Some(Ok(_)) => wrong = Some(usage("an option is given twice")),
                Some(Err(_)) => wrong = Some(usage("an argument is not valid UTF-8")),
                None => wrong = Some(usage(format!("{name} needs a value"))),
            }
        }
        (wrong.map_or(Ok(Self(taken)), Err), rest)
    }

    pub fn value(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.as_str())
    }

    /// Refuse what the command does not take.
    pub fn allow(&self, names: &[&str]) -> Result<(), Failure> {
        match self.0.iter().find(|(n, _)| !names.contains(n)) {
            Some((name, _)) => Err(usage(format!("{name} is not an option of this command"))),
            None => Ok(()),
        }
    }
}

pub fn orchestrator(args: impl Iterator<Item = OsString>) -> ExitCode {
    let (options, rest) = Options::take(args, &[&ASSIGN_OPTIONS[..], &[PROJECTS]].concat());
    finish(rest.into_iter(), HELP, |line| run(line, &options?))
}

fn run(line: &Line, options: &Options) -> Result<String, Failure> {
    let words: Vec<&str> = line.words.iter().map(String::as_str).collect();
    let (project, names) = match words.as_slice() {
        ["assign", project, names @ ..] => (project, names),
        [verb @ ("stop" | "start"), project] => {
            options.allow(&[])?;
            return stop_or_start(line, *verb == "stop", project);
        }
        ["configure", target, names @ ..] => {
            options.allow(&[PROJECTS])?;
            line.allow(&[], &["--shared-agents"])?;
            let shared = line.flag("--shared-agents");
            return configure(target, names, options.value(PROJECTS), shared);
        }
        ["status"] => {
            options.allow(&[])?;
            line.allow(&["--orchestrator"], &[])?;
            return status(line);
        }
        _ => {
            return Err(usage(
                "expected 'assign <project> <env>...', 'stop <project>', 'start <project>', \
                 'configure <orchestrator> [<env>...]' or 'status' (see --help)",
            ))
        }
    };
    if names.is_empty() {
        return Err(usage("assign needs at least one environment"));
    }
    options.allow(&ASSIGN_OPTIONS)?;
    line.allow(&["--orchestrator"], &[])?;
    operator_only(&actor())?;
    let number = |name: &str| {
        options
            .value(name)
            .map(|v| {
                v.parse::<u64>()
                    .map_err(|_| usage(format!("{name} must be a whole number")))
            })
            .transpose()
    };
    let max_attempts = number("--max-attempts")?;
    let session_timeout = number("--session-timeout")?;
    let target = find(line.value("--orchestrator").unwrap_or(LOCAL))?;
    // The orchestrator reaches them by these names: a misspelt one would only show later.
    for name in names {
        find(name)?;
    }
    check_role(&target)?;
    check_free(&target, project)?;
    let mut args = Map::new();
    args.insert("project".into(), json!(project));
    args.insert("environments".into(), json!(names));
    for (name, value) in [
        ("max_attempts", max_attempts),
        ("session_timeout_seconds", session_timeout),
    ] {
        if let Some(value) = value {
            args.insert(name.into(), json!(value));
        }
    }
    target
        .orchestrator("project.assign", args, &actor())
        .map_err(|p| of(&target.name, &p))?;
    Ok(format!(
        "{}: managed by the orchestrator of {}, tasks on {}\n",
        plain(project),
        target.name,
        names.join(", ")
    ))
}

fn stop_or_start(line: &Line, stop: bool, project: &str) -> Result<String, Failure> {
    let flags: &[&str] = if stop { &["--stop-tasks"] } else { &[] };
    line.allow(&["--orchestrator"], flags)?;
    operator_only(&actor())?;
    let target = find(line.value("--orchestrator").unwrap_or(LOCAL))?;
    let mut args = Map::new();
    args.insert("project".into(), json!(project));
    if line.flag("--stop-tasks") {
        args.insert("stop_tasks".into(), json!(true));
    }
    let command = if stop {
        "project.stop"
    } else {
        "project.start"
    };
    let answer = target
        .orchestrator(command, args, &actor())
        .map_err(|problem| {
            let mut failure = of(&target.name, &problem);
            if matches!(&problem, Problem::Refused(e) if e.code == ErrorCode::TasksRunning) {
                failure
                    .message
                    .push_str("; --stop-tasks stops them, and they wait again");
            }
            failure
        })?;
    let project = plain(project);
    if !stop {
        return Ok(format!("{project}: started on {}\n", target.name));
    }
    let halted = answer["tasks"].as_array().map_or(0, Vec::len);
    Ok(format!(
        "{project}: stopped on {}, {halted} task(s) at work put back to waiting\n",
        target.name
    ))
}

/// Give a remote orchestrator what it needs of this workstation, and nothing else of it.
fn configure(
    target: &str,
    names: &[&str],
    projects: Option<&str>,
    shared_agents: bool,
) -> Result<String, Failure> {
    operator_only(&actor())?;
    if target == LOCAL {
        return Err(usage(
            "the local orchestrator already uses the configuration of this workstation",
        ));
    }
    let target = find(target)?;
    let folder = environments::folder().map_err(failed)?;
    let mut given = Vec::new();
    for name in names {
        if *name == LOCAL {
            return Err(usage(
                "'local' is this workstation: a remote orchestrator cannot reach it",
            ));
        }
        let Some(named) = find(name)?.remote else {
            continue;
        };
        let host_key = std::fs::read_to_string(environments::key_file(&folder, name))
            .map_err(|e| failed(format!("cannot read the host key of {name}: {e}")))?;
        given.push(json!({
            "name": named.name, "address": named.address,
            "fingerprint": named.fingerprint, "host_key": host_key,
        }));
    }
    let text = matrix()?;
    check_role(&target)?;
    let projects = projects_of(&target, projects)?;
    let matrix = matrix_of(&text, &projects)?;
    let mut args = Map::new();
    args.insert("matrix".into(), json!(matrix));
    if !given.is_empty() {
        args.insert("environments".into(), json!(given));
    }
    // An older orchestrator does not know this argument.
    if shared_agents {
        args.insert("shared_agents".into(), json!(true));
    }
    let answer = target
        .orchestrator("configuration.import", args, &actor())
        .map_err(|p| of(&target.name, &p))?;
    let known: Vec<String> =
        client::typed(answer["environments"].clone()).map_err(|p| of(&target.name, &p))?;
    // It comes from the other machine and is to be pasted as root.
    let key = answer["public_key"]
        .as_str()
        .filter(|key| is_public_key(key))
        .ok_or_else(|| failed("the orchestrator did not answer with a public key"))?;
    let known = if known.is_empty() {
        "none yet".into()
    } else {
        plain(&known.join(", "))
    };
    Ok(format!(
        "{}: configured. Environments: {known}. Projects: {}\n\
         Its key, to authorize on each of them, for the agent account, in the file of root that \
         sshd reads. Where a project is in a group, write <group>/<project>:\n\
         restrict,from=\"{TAILNET}\",command=\"{GATE} {}\" {key}\n",
        target.name,
        projects.join(", "),
        projects.join(" ")
    ))
}

/// The addresses Tailscale gives.
const TAILNET: &str = "100.64.0.0/10,fd7a:115c:a1e0::/48";
const GATE: &str = "/usr/local/bin/spillway-env gate orchestrator";

/// The projects the orchestrator manages now, and those given. They go into the line that root
/// pastes: each one is checked, whoever named it.
fn projects_of(target: &Environment, given: Option<&str>) -> Result<Vec<String>, Failure> {
    let status = ask_status(target).map_err(|p| of(&target.name, &p))?;
    let managed: Vec<Managed> =
        client::typed(status["projects"].clone()).map_err(|p| of(&target.name, &p))?;
    let mut projects: Vec<String> = managed.into_iter().map(|p| p.project).collect();
    projects.extend(
        given
            .into_iter()
            .flat_map(|g| g.split(','))
            .map(String::from),
    );
    projects.sort();
    projects.dedup();
    if let Some(wrong) = projects.iter().find(|p| !is_project_id(p)) {
        return Err(usage(format!("'{}' is not a project", plain(wrong))));
    }
    if projects.is_empty() {
        return Err(usage(format!(
            "this orchestrator manages no project yet: name them with {PROJECTS}"
        )));
    }
    Ok(projects)
}

/// The matrix with these projects only, and without its comments. A project it does not name is
/// private and has no default level.
fn matrix_of(text: &str, projects: &[String]) -> Result<String, Failure> {
    let cannot = |_| failed("the matrix cannot be rewritten");
    let mut matrix: toml::Table = text.parse().map_err(|_| cannot(()))?;
    if let Some(toml::Value::Table(listed)) = matrix.get_mut("projects") {
        listed.retain(|name, _| projects.iter().any(|p| p == name));
    }
    toml::to_string(&matrix).map_err(|_| cannot(()))
}

fn is_public_key(text: &str) -> bool {
    text.strip_prefix("ssh-ed25519 ").is_some_and(|key| {
        !key.is_empty()
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
    })
}

/// The matrix file of this workstation, checked.
fn matrix() -> Result<String, Failure> {
    let path = spillway_routing::default_path(&|name| std::env::var_os(name)).map_err(failed)?;
    spillway_routing::load(&path).map_err(|e| {
        failed(match e {
            LoadError::Unusable(why) | LoadError::Io(why) => why,
            LoadError::Invalid(_) => {
                "the matrix is refused: see 'spillway routing check'".to_string()
            }
        })
    })?;
    std::fs::read_to_string(&path).map_err(|e| failed(format!("cannot read the matrix: {e}")))
}

/// What each orchestrator says it manages. Read only.
fn status(line: &Line) -> Result<String, Failure> {
    let asked = line.value("--orchestrator");
    let list = match asked {
        Some(name) => vec![find(name)?],
        None => every_environment()?,
    };
    let mut values = Vec::new();
    let mut rows = Vec::new();
    for environment in &list {
        let name = environment.name.as_str();
        let answer = ask_status(environment).and_then(|status| {
            let projects: Vec<Managed> = client::typed(status["projects"].clone())?;
            Ok((status, projects))
        });
        match answer {
            Ok((status, projects)) => {
                for warning in status["warnings"].as_array().into_iter().flatten() {
                    if let Some(warning) = warning.as_str() {
                        eprintln!("spillway: {name}: warning: {}", plain(warning));
                    }
                }
                let state = status["state"].as_str().unwrap_or("-");
                if projects.is_empty() {
                    rows.push([name, state, "-", "-", "-"].map(String::from).into());
                }
                for p in projects {
                    // A project can be stopped alone.
                    let state = p.stopped_at.map_or(state, |_| "stopped");
                    rows.push(vec![
                        name.into(),
                        state.into(),
                        p.project,
                        p.environments.join(","),
                        p.assigned_at,
                    ]);
                }
                values.push(json!({
                    "name": name, "state": status["state"], "since": status["since"],
                    "projects": status["projects"], "tasks": status["tasks"],
                    "warnings": status["warnings"],
                }));
            }
            // Asked for by name: say why, with the exit status of the other commands.
            Err(problem) if asked.is_some() => return Err(of(name, &problem)),
            Err(problem) if runs_none(environment, &problem) => {}
            Err(problem) => {
                let reason = problem.text();
                eprintln!("spillway: {name}: {}", plain(&reason));
                let state = match problem {
                    Problem::Unreachable(_) => "unreachable",
                    Problem::Incompatible(_) => "incompatible",
                    Problem::Refused(_) => "error",
                };
                rows.push([name, state, "?", "?", "?"].map(String::from).into());
                values.push(json!({"name": name, "state": state, "reason": reason}));
            }
        }
    }
    Ok(printed(line, &json!({ "orchestrators": values }), || {
        if rows.is_empty() {
            return "no orchestrator among the known environments\n".into();
        }
        let head = [
            "ORCHESTRATOR",
            "STATE",
            "PROJECT",
            "ENVIRONMENTS",
            "ASSIGNED",
        ];
        table(&head, &rows)
    }))
}

/// One project of a `status` answer.
#[derive(Deserialize)]
struct Managed {
    project: String,
    environments: Vec<String>,
    assigned_at: String,
    #[serde(default)]
    stopped_at: Option<String>,
}

fn ask_status(environment: &Environment) -> Result<Value, Problem> {
    environment.orchestrator("status", Map::new(), &actor())
}

/// The local environment, then the named ones.
fn every_environment() -> Result<Vec<Environment>, Failure> {
    let folder = environments::folder().map_err(failed)?;
    let named = environments::read(&folder).map_err(failed)?;
    Ok(std::iter::once(Environment::local())
        .chain(named.into_iter().filter_map(|entry| match entry {
            Entry::Named(n) => Some(Environment {
                name: n.name.clone(),
                remote: Some(n),
            }),
            Entry::Destination(_) => None,
        }))
        .collect())
}

/// Whether a failed `status` only says that no orchestrator is there to ask.
fn runs_none(environment: &Environment, problem: &Problem) -> bool {
    match problem {
        // No orchestrator is installed on this workstation.
        Problem::Unreachable(why)
            if environment.remote.is_none()
                && spillway::programs::is_missing(why, "spillway-orchestrator") =>
        {
            true
        }
        _ => lacks_the_role(environment),
    }
}

/// The roles of an environment: as it says now, or as last read.
fn roles(environment: &Environment) -> Option<Vec<Role>> {
    match environment.info(&actor()) {
        Ok(info) => info.roles,
        Err(_) => client::cached(&environment.name)
            .info
            .and_then(|info| info.roles),
    }
}

fn lacks_the_role(environment: &Environment) -> bool {
    // The workstation runs its own orchestrator whatever its roles say.
    environment.remote.is_some()
        && roles(environment).is_some_and(|r| !r.contains(&Role::Orchestrator))
}

fn check_role(target: &Environment) -> Result<(), Failure> {
    if lacks_the_role(target) {
        return Err(failed(format!(
            "{} does not have the role orchestrator (see 'spillway env set-roles')",
            target.name
        )));
    }
    Ok(())
}

/// No orchestrator other than `target` may already manage the project.
fn check_free(target: &Environment, project: &str) -> Result<(), Failure> {
    let others = every_environment()?
        .into_iter()
        .filter(|e| e.name != target.name);
    for other in others {
        match ask_status(&other) {
            Ok(status) => {
                if manages(&status, project) {
                    return Err(failed(format!(
                        "the orchestrator of {} already manages this project: \
                         see 'spillway task move'",
                        other.name
                    )));
                }
            }
            Err(problem) if runs_none(&other, &problem) => {}
            Err(problem) => {
                let mut failure = of(&other.name, &problem);
                failure.message = format!(
                    "cannot check that {} does not manage this project, nothing was assigned: {}",
                    other.name, failure.message
                );
                return Err(failure);
            }
        }
    }
    Ok(())
}

fn manages(status: &Value, project: &str) -> bool {
    status["projects"]
        .as_array()
        .is_some_and(|p| p.iter().any(|p| p["project"] == project))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken(args: &[&str]) -> (Result<Options, Failure>, Vec<OsString>) {
        Options::take(args.iter().map(OsString::from), &["--title"])
    }

    #[test]
    fn own_options_are_taken_with_their_value() {
        let (options, rest) = taken(&["a", "--title", "-x y", "--env", "b"]);
        let options = options.unwrap();
        assert_eq!(options.value("--title"), Some("-x y"));
        assert_eq!(rest, ["a", "--env", "b"]);
        assert!(options.allow(&["--title"]).is_ok());
        assert_eq!(options.allow(&[]).unwrap_err().status, 2);
    }

    #[test]
    fn an_own_option_needs_one_value() {
        for args in [&["--title"][..], &["--title", "a", "--title", "b"]] {
            assert_eq!(taken(args).0.err().unwrap().status, 2, "{args:?}");
        }
    }

    #[test]
    fn the_matrix_leaves_without_the_other_projects() {
        let text = include_str!("../../spillway-routing/examples/routing.toml");
        let sent = matrix_of(text, &["example-public-project".into()]).unwrap();
        assert!(!sent.contains("example-project"), "{sent}");
        assert!(!sent.contains('#'), "{sent}");
        let (all, sent) = (
            spillway_routing::Matrix::parse(text).unwrap(),
            spillway_routing::Matrix::parse(&sent).unwrap(),
        );
        assert_eq!(all.levels, sent.levels);
        for level in 1..=all.top_level() {
            for lane in [
                spillway_routing::Lane::Agent,
                spillway_routing::Lane::Single,
            ] {
                assert_eq!(all.models_at(level, lane), sent.models_at(level, lane));
            }
        }
        assert_eq!(all.parameters, sent.parameters);
        assert_eq!(all.level_5_agents(), sent.level_5_agents());
        assert!(!sent.project_is_private("example-public-project"));
        assert!(sent.project_is_private("example-project"));
    }

    #[test]
    fn a_public_key_holds_nothing_else() {
        assert!(is_public_key("ssh-ed25519 AAAAC3Nz+/="));
        for bad in [
            "",
            "ssh-ed25519 ",
            "ssh-rsa AAAA",
            "ssh-ed25519 AAAA\nssh-ed25519 BBBB",
            "command=\"sh\" ssh-ed25519 AAAA",
        ] {
            assert!(!is_public_key(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_project_is_managed_when_the_status_lists_it() {
        let status = json!({"projects": [{"project": "demo"}]});
        assert!(manages(&status, "demo"));
        assert!(!manages(&status, "other"));
        assert!(!manages(&json!({}), "demo"));
    }
}
