//! `spillway env` and `spillway workspace`: the same commands for every environment. Plain
//! tables without colour; `--json` for tools; failures on stderr with a stable exit status.

use std::ffi::OsString;
use std::io::{BufRead, IsTerminal, Write};
use std::path::Path;
use std::process::{Command, ExitCode};
use std::thread;

use serde_json::{json, Map, Value};
use spillway_common::envelope::Event;
use spillway_common::environment::{EnvironmentInfo, Kind};
use spillway_common::request::Actor;
use spillway_common::workspace::Workspace;
use spillway_log::view;
use spillway_routing::plain;

use crate::client::{self, Environment, Problem, State};
use crate::environments::{self, Entry, Named, LOCAL};
use crate::routing::emit;
use crate::transport::{Pin, Target};

const EXIT_FAILURE: u8 = 1;
const EXIT_USAGE: u8 = 2;
/// Workspaces at once on the workstation.
const LOCAL_WORKSPACES: std::ops::RangeInclusive<u32> = 1..=16;

const ENV_HELP: &str = "\
spillway env: the environments of this workstation

Usage: spillway env <command> [--json]

Commands:
  ls                           every environment, its state and its use
  info <name>                  roles and limits of one environment
  add <name> <user@server> [--fingerprint SHA256:...]
                               confirm the host key of a machine and add it
  rm <name>                    stop managing it; nothing is erased on the machine
  set-limit <name> --max-workspaces <n>|--max-runs <n>
  set-roles <name> <role,...>  dev, runner, orchestrator

'local' is this workstation and is always listed. SSH by key only; a port or a key
is set in ~/.ssh/config for the server name.

Exit status: 0 done, 1 failure, 2 invalid usage, 3 incompatible contract,
4 environment unreachable.
";

const WORKSPACE_HELP: &str = "\
spillway workspace: the workspaces of every environment

Usage: spillway workspace <command> [--json]

Commands:
  ls [--env <name>]            workspaces of all environments, or of one
  up <project> <branch> [--base <ref>] --env <name>
  down <slug> [--force] --env <name>

--env may be left out when only 'local' is known.

An unreachable environment is listed with its last known workspaces, marked stale.

Exit status: 0 done (ls: also when an environment is stale), 1 failure,
2 invalid usage, 3 incompatible contract, 4 environment unreachable.
";

pub struct Failure {
    pub status: u8,
    pub message: String,
}

pub fn usage(message: impl Into<String>) -> Failure {
    Failure {
        status: EXIT_USAGE,
        message: message.into(),
    }
}

pub fn failed(message: impl Into<String>) -> Failure {
    Failure {
        status: EXIT_FAILURE,
        message: message.into(),
    }
}

pub fn of(name: &str, problem: &Problem) -> Failure {
    Failure {
        status: problem.exit_status(),
        message: format!("{name}: {}", problem.text()),
    }
}

/// The words and options of a command line.
#[derive(Default)]
pub struct Line {
    pub words: Vec<String>,
    json: bool,
    flags: Vec<String>,
    values: Vec<(String, String)>,
}

impl Line {
    /// `None` when help is asked for.
    fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Option<Self>, Failure> {
        let text = |a: OsString| {
            a.into_string()
                .map_err(|_| usage("an argument is not valid UTF-8"))
        };
        let mut line = Self::default();
        while let Some(arg) = args.next() {
            let arg = text(arg)?;
            match arg.as_str() {
                "-h" | "--help" => return Ok(None),
                "--json" => line.json = true,
                "--force" | "--public" | "--rotate" => line.flags.push(arg),
                "--env" | "--base" | "--fingerprint" | "--max-workspaces" | "--max-runs"
                | "--client-id" | "--page" | "--owner" | "--branch" | "--spillway-version"
                | "--clone" | "--orchestrator" | "--from" | "--to" => {
                    let value = args
                        .next()
                        .ok_or_else(|| usage(format!("{arg} needs a value")))?;
                    line.values.push((arg, text(value)?));
                }
                option if option.starts_with('-') => {
                    return Err(usage(format!("unknown option '{}'", plain(option))))
                }
                _ => line.words.push(arg),
            }
        }
        Ok(Some(line))
    }

    pub fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f == name)
    }

    pub fn value(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// Refuse what the command does not take: ignoring it could change what was asked.
    pub fn allow(&self, options: &[&str], flags: &[&str]) -> Result<(), Failure> {
        if let Some((name, _)) = self
            .values
            .iter()
            .find(|(n, _)| !options.contains(&n.as_str()))
        {
            return Err(usage(format!("{name} is not an option of this command")));
        }
        if options
            .iter()
            .any(|o| self.values.iter().filter(|(n, _)| n == o).count() > 1)
        {
            return Err(usage("an option is given twice"));
        }
        if let Some(flag) = self.flags.iter().find(|f| !flags.contains(&f.as_str())) {
            return Err(usage(format!("{flag} is not an option of this command")));
        }
        Ok(())
    }
}

/// An agent running the client declares its model, not the operator.
pub fn actor() -> Actor {
    match std::env::var("SPILLWAY_MODEL") {
        Ok(model) if model != "human" => model.parse().unwrap_or_default(),
        _ => Actor::Operator,
    }
}

pub fn operator_only(actor: &Actor) -> Result<(), Failure> {
    if *actor == Actor::Operator {
        Ok(())
    } else {
        Err(failed("only the operator may do this"))
    }
}

pub fn env(args: impl Iterator<Item = OsString>) -> ExitCode {
    finish(args, ENV_HELP, run_env)
}

pub fn workspace(args: impl Iterator<Item = OsString>) -> ExitCode {
    finish(args, WORKSPACE_HELP, run_workspace)
}

pub fn finish(
    args: impl Iterator<Item = OsString>,
    help: &str,
    run: impl FnOnce(&Line) -> Result<String, Failure>,
) -> ExitCode {
    let done = match Line::parse(args) {
        Ok(Some(line)) if !line.words.is_empty() => run(&line),
        Ok(_) => return emit(help, 0),
        Err(failure) => Err(failure),
    };
    match done {
        Ok(text) => emit(&text, 0),
        Err(failure) => {
            eprintln!("spillway: {}", failure.message);
            ExitCode::from(failure.status)
        }
    }
}

fn entries() -> Result<Vec<Entry>, Failure> {
    environments::folder()
        .and_then(|folder| environments::read(&folder))
        .map_err(failed)
}

/// The local environment, then the named ones; and the destinations without a name.
fn known() -> Result<(Vec<Environment>, Vec<String>), Failure> {
    let mut named = vec![Environment::local()];
    let mut bare = Vec::new();
    for entry in entries()? {
        match entry {
            Entry::Named(n) => named.push(Environment {
                name: n.name.clone(),
                remote: Some(n),
            }),
            Entry::Destination(d) => bare.push(d),
        }
    }
    Ok((named, bare))
}

pub fn find(name: &str) -> Result<Environment, Failure> {
    known()?
        .0
        .into_iter()
        .find(|e| e.name == name)
        .ok_or_else(|| {
            failed(format!(
                "unknown environment '{}': see 'spillway env ls'",
                plain(name)
            ))
        })
}

/// Read every environment at the same time; the order is kept.
fn read_all(list: &[Environment]) -> Vec<(&Environment, State, Option<Problem>)> {
    let actor = actor();
    thread::scope(|scope| {
        let calls: Vec<_> = list
            .iter()
            .map(|e| {
                let actor = &actor;
                (e, scope.spawn(move || client::refresh(e, actor)))
            })
            .collect();
        calls
            .into_iter()
            .map(|(e, call)| {
                let (state, problem) = call.join().unwrap_or_else(|_| {
                    let problem = Problem::Unreachable("internal error".into());
                    (client::cached(&e.name), Some(problem))
                });
                (e, state, problem)
            })
            .collect()
    })
}

/// The state of an environment in one word.
fn status(problem: Option<&Problem>) -> &'static str {
    match problem {
        None => "ok",
        Some(Problem::Unreachable(_)) => "stale",
        Some(Problem::Incompatible(_)) => "incompatible",
        Some(Problem::Refused(_)) => "error",
    }
}

/// Columns as wide as their widest value, separated by two spaces.
pub fn table(head: &[&str], rows: &[Vec<String>]) -> String {
    let rows: Vec<Vec<String>> = std::iter::once(head.iter().map(|h| h.to_string()).collect())
        .chain(rows.iter().map(|r| r.iter().map(|c| plain(c)).collect()))
        .collect();
    let widths: Vec<usize> = (0..head.len())
        .map(|i| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0))
        .collect();
    rows.iter()
        .map(|row| {
            let line: String = row
                .iter()
                .zip(&widths)
                .map(|(cell, width)| format!("{cell:<width$}  "))
                .collect();
            format!("{}\n", line.trim_end())
        })
        .collect()
}

pub fn printed(line: &Line, value: &Value, text: impl FnOnce() -> String) -> String {
    if line.json {
        // An environment's text may be in it: nothing a terminal would act on goes out as is.
        let text = view::json(value).expect("a value serializes");
        format!("{text}\n")
    } else {
        text()
    }
}

fn or_dash(value: Option<impl ToString>) -> String {
    value.map_or_else(|| "-".into(), |v| v.to_string())
}

fn roles(info: Option<&EnvironmentInfo>) -> String {
    or_dash(info.and_then(|i| i.roles.as_ref()).map(|roles| {
        roles
            .iter()
            .map(|r| r.as_str())
            .collect::<Vec<_>>()
            .join(",")
    }))
}

fn run_env(line: &Line) -> Result<String, Failure> {
    let words: Vec<&str> = line.words.iter().map(String::as_str).collect();
    match words[..] {
        ["ls"] => {
            line.allow(&[], &[])?;
            list_environments(line)
        }
        ["info", name] => {
            line.allow(&[], &[])?;
            info(line, &find(name)?)
        }
        ["add", name, address] => {
            line.allow(&["--fingerprint"], &[])?;
            add(line, name, address)
        }
        ["rm", name] => {
            line.allow(&[], &[])?;
            remove(line, name)
        }
        ["set-limit", name] => {
            line.allow(&["--max-workspaces", "--max-runs"], &[])?;
            set_limit(line, &find(name)?)
        }
        ["set-roles", name, roles] => {
            line.allow(&[], &[])?;
            set_roles(line, &find(name)?, roles)
        }
        _ => Err(usage(
            "unknown command or arguments (see 'spillway env --help')",
        )),
    }
}

fn list_environments(line: &Line) -> Result<String, Failure> {
    let (list, bare) = known()?;
    let read = read_all(&list);
    let mut values = Vec::new();
    let mut rows = Vec::new();
    for (environment, state, problem) in &read {
        let info = state.info.as_ref();
        let status = status(problem.as_ref());
        let address = environment.remote.as_ref().map(|n| n.address.clone());
        let used = state.workspaces.as_ref().map(Vec::len);
        let reason = problem.as_ref().map(Problem::text);
        if let Some(reason) = &reason {
            eprintln!("spillway: {}: {}", environment.name, plain(reason));
        }
        rows.push(vec![
            environment.name.clone(),
            or_dash(address.as_deref()),
            status.into(),
            or_dash(state.version.as_deref()),
            roles(info),
            format!(
                "{}/{}",
                or_dash(used),
                or_dash(info.map(|i| i.limits.max_workspaces))
            ),
            or_dash(state.last_contact.as_deref()),
        ]);
        values.push(json!({
            "name": environment.name, "address": address, "status": status, "reason": reason,
            "version": state.version, "last_contact": state.last_contact, "info": info,
            "workspaces": used,
        }));
    }
    for destination in bare {
        let reason = "no confirmed host key: add it with 'spillway env add'";
        eprintln!("spillway: {}: {reason}", plain(&destination));
        rows.push(
            ["-", &destination, "unconfirmed", "-", "-", "-/-", "-"]
                .map(String::from)
                .into(),
        );
        values.push(json!({
            "name": null, "address": destination, "status": "unconfirmed", "reason": reason,
        }));
    }
    let head = [
        "NAME",
        "ADDRESS",
        "STATE",
        "VERSION",
        "ROLES",
        "WORKSPACES",
        "LAST CONTACT",
    ];
    Ok(printed(line, &json!({ "environments": values }), || {
        table(&head, &rows)
    }))
}

fn info(line: &Line, environment: &Environment) -> Result<String, Failure> {
    let (state, problem) = client::refresh(environment, &actor());
    let Some(info) = &state.info else {
        let problem = problem.unwrap_or_else(|| Problem::Unreachable("no data".into()));
        return Err(of(&environment.name, &problem));
    };
    let status = status(problem.as_ref());
    if let Some(problem) = &problem {
        eprintln!("spillway: {}: {}", environment.name, plain(&problem.text()));
    }
    let value = json!({
        "name": environment.name, "status": status, "last_contact": state.last_contact,
        "info": info,
    });
    Ok(printed(line, &value, || {
        let limits = &info.limits;
        let rows = [
            ("NAME", environment.name.clone()),
            ("STATE", status.into()),
            ("LAST CONTACT", or_dash(state.last_contact.as_deref())),
            ("ROLES", roles(Some(info))),
            ("VERSION", info.version.clone()),
            ("MAX WORKSPACES", limits.max_workspaces.to_string()),
            ("CEILING", or_dash(limits.ceiling)),
            ("MAX RUNS", or_dash(limits.max_runs)),
            ("RUNS CEILING", or_dash(limits.runs_ceiling)),
            ("RUNNER", or_dash(info.runner.as_deref())),
        ];
        rows.iter()
            .map(|(name, value)| format!("{name:<16}{}\n", plain(value)))
            .collect()
    }))
}

/// The fingerprint of the one key of a known hosts file.
fn fingerprint(file: &Path) -> Option<String> {
    let output = Command::new("ssh-keygen")
        .arg("-l")
        .arg("-f")
        .arg(file)
        .output()
        .ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    let mut lines = text.lines();
    let found = lines.next()?.split_whitespace().nth(1)?;
    (output.status.success() && lines.next().is_none() && found.starts_with("SHA256:"))
        .then(|| found.to_string())
}

/// The operator accepts the key: by giving its fingerprint, or at the terminal.
fn confirm(line: &Line, address: &str, found: &str) -> Result<(), Failure> {
    let shown = format!("host key fingerprint of {address}: {}", plain(found));
    if let Some(expected) = line.value("--fingerprint") {
        return if expected == found {
            Ok(())
        } else {
            Err(failed(format!(
                "{shown}, which is not the one given: nothing was added"
            )))
        };
    }
    if !std::io::stdin().is_terminal() {
        return Err(failed(format!(
            "{shown}. Check it on the machine, then run again with --fingerprint"
        )));
    }
    eprint!("{shown}\nType 'yes' if it is the key of that machine: ");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().lock().read_line(&mut answer);
    if answer.trim() == "yes" {
        Ok(())
    } else {
        Err(failed("not confirmed: nothing was added"))
    }
}

fn add(line: &Line, name: &str, address: &str) -> Result<String, Failure> {
    operator_only(&actor())?;
    environments::check_name(name).map_err(usage)?;
    environments::check_address(address).map_err(usage)?;
    let taken = || format!("an environment named '{name}' is already known");
    if entries()?
        .iter()
        .any(|e| matches!(e, Entry::Named(n) if n.name == name))
    {
        return Err(failed(taken()));
    }
    let folder = environments::folder().map_err(failed)?;
    let file = environments::key_file(&folder, name);
    // The key is recorded aside and kept only once confirmed.
    let aside = file.with_file_name(format!(".{name}.{}", std::process::id()));
    environments::write_private(&aside, "").map_err(failed)?;
    let added = (|| {
        let target = Target::Remote {
            address: address.into(),
            pin: Pin {
                name: name.into(),
                file: aside.clone(),
                learn: true,
            },
        };
        let version = client::version_of(&target).map_err(|p| of(name, &p))?;
        let found = fingerprint(&aside)
            .ok_or_else(|| failed("cannot read the host key of the machine: nothing was added"))?;
        confirm(line, address, &found)?;
        let named = Named {
            name: name.into(),
            address: address.into(),
            fingerprint: found,
        };
        environments::update(&folder, |list| {
            if list
                .iter()
                .any(|e| matches!(e, Entry::Named(n) if n.name == name))
            {
                return Err(taken());
            }
            std::fs::rename(&aside, &file).map_err(|e| format!("cannot keep the key: {e}"))?;
            // The same destination without a name is now this entry.
            list.retain(|e| !matches!(e, Entry::Destination(d) if d == address));
            list.push(Entry::Named(named.clone()));
            Ok(())
        })
        .map_err(failed)?;
        Ok((version, named))
    })();
    let _ = std::fs::remove_file(&aside);
    let (version, named) = added?;
    client::forget(name);
    let blocked = client::compatible(&version).err().map(|p| p.text());
    if let Some(why) = &blocked {
        eprintln!("spillway: {name}: added, every action is blocked: {why}");
    }
    let value = json!({
        "name": named.name, "address": named.address, "fingerprint": named.fingerprint,
        "version": version.version, "blocked": blocked,
    });
    Ok(printed(line, &value, || format!("added {name}\n")))
}

fn remove(line: &Line, name: &str) -> Result<String, Failure> {
    operator_only(&actor())?;
    if name == LOCAL {
        return Err(failed("this workstation cannot be removed"));
    }
    find(name)?;
    let folder = environments::folder().map_err(failed)?;
    environments::update(&folder, |list| {
        list.retain(|e| !matches!(e, Entry::Named(n) if n.name == name));
        Ok(())
    })
    .map_err(failed)?;
    let _ = std::fs::remove_file(environments::key_file(&folder, name));
    client::forget(name);
    Ok(printed(line, &json!({ "removed": name }), || {
        format!("removed {name}: nothing was erased on the machine\n")
    }))
}

/// A change of an environment's settings, after the version check.
fn request(
    line: &Line,
    environment: &Environment,
    command: &str,
    args: Map<String, Value>,
) -> Result<String, Failure> {
    let actor = actor();
    operator_only(&actor)?;
    let fail = |p: Problem| of(&environment.name, &p);
    environment.version().map_err(fail)?;
    let data = environment.read(command, args, &actor).map_err(fail)?;
    Ok(printed(line, &data, || {
        format!("{}: request accepted\n", environment.name)
    }))
}

fn set_limit(line: &Line, environment: &Environment) -> Result<String, Failure> {
    let (option, key) = match (line.value("--max-workspaces"), line.value("--max-runs")) {
        (Some(_), None) => ("--max-workspaces", "max_workspaces"),
        (None, Some(_)) => ("--max-runs", "max_runs"),
        _ => return Err(usage("give one of --max-workspaces and --max-runs")),
    };
    let number: u32 = line
        .value(option)
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| usage(format!("{option} needs a number")))?;
    // A remote environment has its own ceiling, which it checks. The `spillway-env` of this
    // machine can be one: it says which it is.
    if environment.remote.is_none()
        && key == "max_workspaces"
        && !LOCAL_WORKSPACES.contains(&number)
        && is_local(environment)?
    {
        return Err(usage(format!(
            "the limit of this workstation goes from {} to {}",
            LOCAL_WORKSPACES.start(),
            LOCAL_WORKSPACES.end()
        )));
    }
    let args = Map::from_iter([(key.to_string(), json!(number))]);
    request(line, environment, "environment.request-limit", args)
}

fn is_local(environment: &Environment) -> Result<bool, Failure> {
    let actor = actor();
    operator_only(&actor)?;
    let fail = |p: Problem| of(&environment.name, &p);
    environment.version().map_err(fail)?;
    Ok(environment.info(&actor).map_err(fail)?.kind == Kind::Local)
}

fn set_roles(line: &Line, environment: &Environment, roles: &str) -> Result<String, Failure> {
    let roles: Vec<&str> = roles.split(',').collect();
    if roles
        .iter()
        .any(|r| !matches!(*r, "dev" | "runner" | "orchestrator"))
    {
        return Err(usage(
            "roles are dev, runner and orchestrator, separated by ','",
        ));
    }
    let args = Map::from_iter([("roles".to_string(), json!(roles))]);
    request(line, environment, "environment.request-roles", args)
}

fn run_workspace(line: &Line) -> Result<String, Failure> {
    let words: Vec<&str> = line.words.iter().map(String::as_str).collect();
    match words[..] {
        ["ls"] => {
            line.allow(&["--env"], &[])?;
            list_workspaces(line)
        }
        ["up", project, branch] => {
            line.allow(&["--env", "--base"], &[])?;
            let mut args = Map::from_iter([
                ("repo".to_string(), json!(project)),
                ("branch".to_string(), json!(branch)),
            ]);
            if let Some(base) = line.value("--base") {
                args.insert("base".into(), json!(base));
            }
            act(line, "workspace.up", args)
        }
        ["down", slug] => {
            line.allow(&["--env"], &["--force"])?;
            let mut args = Map::from_iter([("slug".to_string(), json!(slug))]);
            if line.flag("--force") {
                operator_only(&actor())?;
                args.insert("force".into(), json!(true));
            }
            act(line, "workspace.down", args)
        }
        _ => Err(usage(
            "unknown command or arguments (see 'spillway workspace --help')",
        )),
    }
}

fn list_workspaces(line: &Line) -> Result<String, Failure> {
    let (list, bare) = match line.value("--env") {
        Some(name) => (vec![find(name)?], Vec::new()),
        None => known()?,
    };
    let mut rows = Vec::new();
    let mut values = Vec::new();
    for (environment, state, problem) in read_all(&list) {
        let name = &environment.name;
        let status = status(problem.as_ref());
        let reason = problem.as_ref().map(Problem::text);
        if let Some(reason) = &reason {
            eprintln!("spillway: {name}: {}", plain(reason));
        }
        let seen = match (&problem, &state.last_contact) {
            (None, _) => status.to_string(),
            (Some(_), Some(at)) => format!("{status}, last read {at}"),
            (Some(_), None) => format!("{status}, never read"),
        };
        let workspaces: &[Workspace] = state.workspaces.as_deref().unwrap_or_default();
        // An environment that cannot be read is never shown as empty.
        if workspaces.is_empty() && problem.is_some() {
            let mut row = vec![name.clone(), "?".into()];
            row.extend(["-"; 4].map(String::from));
            row.push(seen.clone());
            rows.push(row);
        }
        for w in workspaces {
            rows.push(vec![
                name.clone(),
                w.slug.clone(),
                w.project.clone(),
                w.branch.clone(),
                w.state.as_str().into(),
                or_dash(w.url.as_deref()),
                seen.clone(),
            ]);
        }
        values.push(json!({
            "name": name, "status": status, "reason": reason,
            "last_contact": state.last_contact, "workspaces": state.workspaces,
        }));
    }
    for destination in bare {
        eprintln!(
            "spillway: {}: not listed, no confirmed host key (see 'spillway env ls')",
            plain(&destination)
        );
    }
    let head = [
        "ENVIRONMENT",
        "SLUG",
        "PROJECT",
        "BRANCH",
        "STATE",
        "URL",
        "SEEN",
    ];
    Ok(printed(line, &json!({ "environments": values }), || {
        table(&head, &rows)
    }))
}

pub fn progress(event: Event) {
    let text = match event {
        Event::Step { message, .. } => message,
        Event::Output { line, .. } => line,
        Event::Warning { message, .. } => format!("warning: {message}"),
        Event::Unrecognised => return,
    };
    // Marked as the words of the environment.
    eprintln!("environment | {}", plain(&text));
}

/// `workspace.up` and `workspace.down` on the chosen environment.
fn act(line: &Line, command: &str, args: Map<String, Value>) -> Result<String, Failure> {
    let environment = match line.value("--env") {
        Some(name) => find(name)?,
        None => {
            let (mut list, bare) = known()?;
            if list.len() > 1 || !bare.is_empty() {
                return Err(usage("several environments are known: give --env <name>"));
            }
            list.remove(0)
        }
    };
    let actor = actor();
    let fail = |p: Problem| of(&environment.name, &p);
    environment.version().map_err(fail)?;
    let data = environment
        .long(command, args, &actor, progress)
        .map_err(|problem| {
            let mut failure = fail(problem);
            if failure.status == 4 {
                failure.message +=
                    "\nThe command may still be running there: see 'spillway workspace ls'.";
            }
            failure
        })?;
    // Keeps the last known state up to date.
    client::refresh(&environment, &actor);
    if command == "workspace.up" {
        let w: Workspace = client::typed(data.clone()).map_err(fail)?;
        return Ok(printed(line, &data, || {
            format!(
                "{} {} {}\n",
                plain(&w.slug),
                w.state.as_str(),
                plain(w.url.as_deref().unwrap_or("-"))
            )
        }));
    }
    Ok(printed(line, &data, || "removed\n".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_is_aligned_and_escaped() {
        let rows = [vec!["a\u{1b}".to_string(), "b".into()]];
        assert_eq!(table(&["N", "X"], &rows), "N        X\na\\u{1b}  b\n");
    }
}
