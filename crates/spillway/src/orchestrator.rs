//! `spillway orchestrator`: give a project to an orchestrator. A project is managed by one
//! orchestrator at a time, and only the client sees them all, so it checks every other one
//! before it assigns.

use std::ffi::OsString;
use std::process::ExitCode;

use serde_json::{json, Map, Value};
use spillway_common::environment::Role;
use spillway_routing::plain;

use crate::client::{self, Environment, Problem};
use crate::env::{actor, failed, find, finish, of, operator_only, usage, Failure, Line};
use crate::environments::{self, Entry, LOCAL};

const HELP: &str = "\
spillway orchestrator: the projects the orchestrators manage

Usage: spillway orchestrator assign <project> <env>... [options]

  assign      the orchestrator starts managing the project; its tasks run on the
              environments given, in this order

Options:
  --orchestrator <env>   the environment the orchestrator runs on (default: local)
  --max-attempts <n>     attempts per task, 1 to 100 (default: 6)
  --session-timeout <s>  seconds an agent session may run, 60 to 86400 (default: 7200)

Every other known environment is asked first: a project that one of them manages, or
that cannot be checked, is not assigned. To change orchestrator, use 'spillway task move'.
";

const OWN_OPTIONS: [&str; 2] = ["--max-attempts", "--session-timeout"];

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
    let (options, rest) = Options::take(args, &OWN_OPTIONS);
    finish(rest.into_iter(), HELP, |line| run(line, &options?))
}

fn run(line: &Line, options: &Options) -> Result<String, Failure> {
    let words: Vec<&str> = line.words.iter().map(String::as_str).collect();
    let ["assign", project, names @ ..] = words.as_slice() else {
        return Err(usage("expected 'assign <project> <env>...' (see --help)"));
    };
    if names.is_empty() {
        return Err(usage("assign needs at least one environment"));
    }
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
    let folder = environments::folder().map_err(failed)?;
    let named = environments::read(&folder).map_err(failed)?;
    let others = std::iter::once(Environment::local())
        .chain(named.into_iter().filter_map(|entry| match entry {
            Entry::Named(n) => Some(Environment {
                name: n.name.clone(),
                remote: Some(n),
            }),
            Entry::Destination(_) => None,
        }))
        .filter(|e| e.name != target.name);
    for other in others {
        match other.orchestrator("status", Map::new(), &actor()) {
            Ok(status) => {
                if manages(&status, project) {
                    return Err(failed(format!(
                        "the orchestrator of {} already manages this project: \
                         see 'spillway task move'",
                        other.name
                    )));
                }
            }
            // No orchestrator is installed on this workstation.
            Err(Problem::Unreachable(why))
                if other.remote.is_none()
                    && why.starts_with("cannot start spillway-orchestrator") => {}
            Err(_) if lacks_the_role(&other) => {}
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
    fn a_project_is_managed_when_the_status_lists_it() {
        let status = json!({"projects": [{"project": "demo"}]});
        assert!(manages(&status, "demo"));
        assert!(!manages(&status, "other"));
        assert!(!manages(&json!({}), "demo"));
    }
}
