//! Putting a repository on an environment, in steps that can each be run again: shared by
//! `spillway project` and the desktop application. The token stays on the workstation; an
//! environment only gets a deploy key, added by hand on GitHub.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use spillway_common::envelope::Event;
use spillway_common::repository::{PreparedKey, Repository, RepositoryList};
use spillway_common::request::Actor;
use spillway_common::workspace::Workspace;
use spillway_routing::plain;

use crate::checks::{self, Wanted};
use crate::client::{self, Environment, Problem};
use crate::environments;
use crate::failure::{coded, failed, of, usage, Failure};
use crate::github::{self, Token};
use crate::{brief, identity, own_key, programs, proposal, release};

const FIRST_BRANCH: &str = "first-workspace";
/// The files named by a failure; the others are counted.
const MAX_PLACES: usize = 3;

/// How a deployment is followed.
pub trait Report {
    /// What the client is doing.
    fn note(&mut self, message: &str);
    /// What the environment says of a long command.
    fn progress(&mut self, event: Event);
    /// GitHub does not accept the deploy key yet. `true` once the operator says it was added:
    /// it is then checked again.
    fn key_added(&mut self, repository: &str, key: &PreparedKey) -> bool;
}

/// Where a deployment that did not fail stands.
pub enum Outcome {
    Done(Workspace),
    /// Done without a first workspace: these fields, needed to start one, are still to be decided.
    Undecided(Vec<String>),
    /// The key is to be added by hand; the deployment is then run again.
    Key(PreparedKey),
}

/// A GitHub owner or repository name, safe in a URL path and as a folder.
pub fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 100
        && !text.starts_with(['-', '.'])
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

pub fn full_name(text: &str) -> Result<&str, Failure> {
    match text.split_once('/') {
        Some((owner, repo)) if is_name(owner) && is_name(repo) && !repo.ends_with(".git") => {
            Ok(text)
        }
        _ => Err(usage("expected <owner>/<repo>")),
    }
}

/// Whether the default branch of the repository holds `path`.
pub fn holds(token: &Token, full: &str, path: &str) -> Result<bool, Failure> {
    let answer = github::get(token, &format!("/repos/{full}/contents/{path}")).map_err(failed)?;
    match answer.status {
        200 => Ok(true),
        404 => Ok(false),
        _ => Err(failed(answer.why())),
    }
}

/// Whether Spillway is adopted by the repository.
pub fn adopted(token: &Token, full: &str) -> Result<bool, Failure> {
    holds(token, full, ".spillway/lock.toml")
}

/// The next step of a deployment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Adopt,
    Key,
    Clone,
    Workspace,
    Done,
}

impl Step {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Adopt => "adopt",
            Self::Key => "key",
            Self::Clone => "clone",
            Self::Workspace => "workspace",
            Self::Done => "done",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Deployment {
    pub repository: String,
    pub env: String,
    pub next: Step,
}

/// The GitHub token of the link, renewed if it has expired.
pub fn token() -> Result<Token, Failure> {
    github::linked(&state_folder()?).map_err(github::failure)
}

pub fn state_folder() -> Result<PathBuf, Failure> {
    state_folder_in(cfg!(windows), |name| std::env::var_os(name))
}

/// `spillway/client` under `%LOCALAPPDATA%` on Windows, and elsewhere under `$XDG_STATE_HOME`
/// or `$HOME/.local/state`.
fn state_folder_in(
    windows: bool,
    var: impl Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, Failure> {
    let absolute = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let (base, needed) = if windows {
        (absolute("LOCALAPPDATA"), "LOCALAPPDATA")
    } else {
        (
            absolute("XDG_STATE_HOME").or_else(|| absolute("HOME").map(|h| h.join(".local/state"))),
            "HOME",
        )
    };
    base.map(|base| base.join("spillway/client"))
        .ok_or_else(|| failed(format!("cannot find the state folder: set {needed}")))
}

const DEPLOYMENTS: &str = "deployments";

pub fn deployments() -> Result<BTreeMap<String, Deployment>, Failure> {
    read_list(DEPLOYMENTS)
}

/// A list of the state folder: `<name>.json`, empty when it is not there.
pub(crate) fn read_list<V: DeserializeOwned>(name: &str) -> Result<BTreeMap<String, V>, Failure> {
    match std::fs::read(state_folder()?.join(format!("{name}.json"))) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|_| failed(format!("the list of {name} is damaged: remove {name}.json"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(failed(format!("cannot read the {name}: {e}"))),
    }
}

fn key_of(repository: &str, env: &str) -> String {
    format!("{repository}@{env}")
}

fn edit<T>(change: impl FnOnce(&mut BTreeMap<String, Deployment>) -> T) -> Result<T, Failure> {
    edit_list(DEPLOYMENTS, change)
}

/// Change a list of the state folder, under the lock the application and the command line share.
pub(crate) fn edit_list<V: Serialize + DeserializeOwned, T>(
    name: &str,
    change: impl FnOnce(&mut BTreeMap<String, V>) -> T,
) -> Result<T, Failure> {
    let folder = state_folder()?;
    let cannot = |e: std::io::Error| failed(format!("cannot lock the {name}: {e}"));
    std::fs::create_dir_all(&folder).map_err(cannot)?;
    let lock = std::fs::File::options()
        .create(true)
        // Windows only locks a file opened for reading or writing.
        .read(true)
        .append(true)
        .open(folder.join(format!("{name}.lock")))
        .map_err(cannot)?;
    lock.lock().map_err(cannot)?;
    let mut all = read_list(name)?;
    let done = change(&mut all);
    let text = serde_json::to_string(&all).map_err(|e| failed(e.to_string()))?;
    environments::write_private(&folder.join(format!("{name}.json")), &text).map_err(failed)?;
    Ok(done)
}

fn save(deployment: &Deployment) -> Result<(), Failure> {
    let key = key_of(&deployment.repository, &deployment.env);
    edit(|all| {
        all.insert(key, deployment.clone());
    })
}

/// The deployment of `full` on `env`: the one that stopped, else a new one from the first step.
/// Nothing is run.
pub fn begin(env: &str, full: &str) -> Result<Deployment, Failure> {
    full_name(full)?;
    edit(|all| {
        let new = Deployment {
            repository: full.into(),
            env: env.into(),
            next: Step::Adopt,
        };
        let held = all.entry(key_of(full, env)).or_insert_with(|| new.clone());
        // A finished one is run again from the start.
        if held.next == Step::Done {
            *held = new;
        }
        held.clone()
    })
}

/// Take a deployment off the list. Only the list: what its steps did on GitHub and on the
/// environment stays. Whether there was one.
pub fn abandon(env: &str, full: &str) -> Result<bool, Failure> {
    full_name(full)?;
    edit(|all| all.remove(&key_of(full, env)).is_some())
}

/// Create the repository, unless an earlier run of this deployment did. Its full name; the
/// deployment is then [`deploy`]. Nothing is created unless every check passes.
pub fn create(
    environment: &Environment,
    owner: Option<&str>,
    name: &str,
    private: bool,
    version: Option<&str>,
    actor: &Actor,
    report: &mut dyn Report,
) -> Result<String, Failure> {
    let version = pinned(version)?;
    if !is_name(name) || name.ends_with(".git") {
        return Err(usage("refused repository name"));
    }
    if owner.is_some_and(|o| !is_name(o)) {
        return Err(usage("refused owner name"));
    }
    // Before creating anything: the environment must be able to take it.
    environment
        .version()
        .map_err(|p| of(&environment.name, &p))?;
    let token = token()?;
    let login = github::login(&token).map_err(failed)?;
    let full = format!("{}/{name}", owner.unwrap_or(&login));
    let known = deployments()?.contains_key(&format!("{full}@{}", environment.name));
    if !known {
        checks::all(environment, Wanted::New { owner, name }, version, actor)?;
        let org = owner.filter(|o| !o.eq_ignore_ascii_case(&login));
        let answer = github::create_repository(&token, org, name, private).map_err(failed)?;
        let by_hand = format!("spillway project deploy {full} --env {}", environment.name);
        match answer.status {
            201 => report.note(&format!("created github.com/{full}")),
            422 => {
                return Err(failed(format!(
                    "the name may already be taken ({}). To use that repository: {by_hand}",
                    answer.why(),
                )))
            }
            403 | 404 => {
                return Err(failed(format!(
                    "GitHub refuses the creation ({}).\nCreate the repository on \
                     https://github.com/new, give the app access to it, then link it:\n  {by_hand}",
                    answer.why()
                )))
            }
            _ => return Err(failed(answer.why())),
        }
        save(&Deployment {
            repository: full.clone(),
            env: environment.name.clone(),
            next: Step::Adopt,
        })?;
        check_access(&token, &full, report);
    }
    Ok(full)
}

/// Say so when the app has no access to a repository just created. Only advice: an error of
/// the check stops nothing.
fn check_access(token: &Token, full: &str, report: &mut dyn Report) {
    let found = github::installations(token).and_then(|installations| {
        let repositories = github::repositories(token, &installations)?;
        Ok((installations, repositories))
    });
    let Ok((installations, repositories)) = found else {
        return;
    };
    let listed = |r: &serde_json::Value| {
        r["full_name"]
            .as_str()
            .is_some_and(|n| n.eq_ignore_ascii_case(full))
    };
    if repositories.iter().any(listed) {
        return;
    }
    let owner = full.split('/').next().unwrap_or_default();
    let settings = installations
        .iter()
        .find(|i| i.account.eq_ignore_ascii_case(owner))
        .and_then(|i| i.settings.as_deref());
    report.note(&format!(
        "The app has no access to {full} yet. Give it access: {}",
        settings.unwrap_or("install the app on this account, from its page on GitHub")
    ));
}

/// `repo.prepare`, and the key shown when GitHub does not accept it yet.
pub fn prepare(
    environment: &Environment,
    full: &str,
    rotate: bool,
    actor: &Actor,
) -> Result<PreparedKey, Failure> {
    let mut args = Map::from_iter([(
        "url".to_string(),
        json!(format!("git@github.com:{full}.git")),
    )]);
    if rotate {
        args.insert("rotate".into(), json!(true));
    }
    let fail = |p: Problem| of(&environment.name, &p);
    let data = environment
        .read("repo.prepare", args, actor)
        .map_err(fail)?;
    client::typed(data).map_err(fail)
}

/// Run `git` or `spillway-project` in the temporary clone. The error holds its last words.
pub(crate) fn tool(
    program: impl AsRef<Path>,
    args: &[&str],
    folder: Option<&Path>,
) -> Result<(), String> {
    ran(program.as_ref(), args, folder).map_err(|(why, _)| why)
}

/// Run `git` with the operator's own access to GitHub. `cannot` words what git says, unless the
/// key of this account waits for its passphrase: that failure has its own code.
pub(crate) fn remote_git(
    args: &[&str],
    folder: Option<&Path>,
    cannot: impl FnOnce(String) -> Failure,
) -> Result<(), Failure> {
    ran(Path::new("git"), args, folder).map_err(|(why, locked)| match locked {
        Some(key) => own_key::is_locked(&key),
        None => cannot(why),
    })
}

/// The error comes with the key that git could not use for want of its passphrase.
fn ran(
    program: &Path,
    args: &[&str],
    folder: Option<&Path>,
) -> Result<(), (String, Option<PathBuf>)> {
    let mut command = Command::new(program);
    programs::quiet(&mut command);
    let is_git = program == Path::new("git");
    if is_git {
        // The repository must not run a script of its own on the workstation.
        command.args(["-c", "core.hooksPath=/dev/null"]);
    }
    command.args(args);
    if let Some(folder) = folder {
        command.current_dir(folder);
    }
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let run = |mut command: Command, started: &dyn Fn(u32)| {
        let child = command.spawn()?;
        started(child.id());
        child.wait_with_output()
    };
    let (output, locked) = if is_git {
        own_key::with_git(command, run)
    } else {
        (run(command, &|_| {}), None)
    };
    let output = output.map_err(|e| (format!("cannot run {}: {e}", program.display()), None))?;
    if output.status.success() {
        return Ok(());
    }
    Err((last_words(&output), locked))
}

/// The end of what a program that failed said.
fn last_words(output: &Output) -> String {
    let mut said = String::from_utf8_lossy(&output.stderr).into_owned();
    said.push_str(&String::from_utf8_lossy(&output.stdout));
    let lines: Vec<_> = said.lines().filter(|l| !l.trim().is_empty()).collect();
    let last = lines[lines.len().saturating_sub(5)..].join(" | ");
    plain(&last.chars().take(600).collect::<String>())
}

/// The code of this program for a problem of `spillway-project init`: the one it already has for the
/// same thing, or that of `init` when the operator can act on it.
fn init_code(code: &str) -> &'static str {
    match code {
        "network_error" => "release_unreachable",
        "release_signature_invalid" => "release_signature",
        "version_not_installed" => "release_no_program",
        "binary_checksum_mismatch" => "binary_checksum_mismatch",
        "path_conflict" => "path_conflict",
        "submodule_present" => "submodule_present",
        "io_error" => "io_error",
        _ => "failed",
    }
}

/// Why `spillway-project init --json` failed. The subject is where: the files, when it names some.
fn init_failure(output: &Output) -> Failure {
    let answer: Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
    let error = &answer["error"];
    let Some(code) = error["code"].as_str() else {
        let why = last_words(output);
        return failed(format!("spillway-project init failed: {why}"));
    };
    let problems = error["details"]["problems"].as_array();
    // A version from before the details tells the code and the message alone.
    let problems = match problems {
        Some(found) if !found.is_empty() => found.as_slice(),
        _ => std::slice::from_ref(error),
    };
    let word = |problem: &Value, key: &str| problem[key].as_str().unwrap_or("").to_string();
    // Several problems share a code; else the first one is told, the message has them all.
    let code = problems[0]["code"].as_str().unwrap_or(code);
    let mut places: Vec<_> = problems
        .iter()
        .filter(|p| p["code"] == code)
        .map(|p| word(p, "path"))
        .filter(|path| !path.is_empty())
        .collect();
    let more = places.len().saturating_sub(MAX_PLACES);
    places.truncate(MAX_PLACES);
    if more > 0 {
        places.push(format!("+{more}"));
    }
    let said: Vec<_> = problems
        .iter()
        .map(|p| {
            let place = Some(word(p, "path")).filter(|path| !path.is_empty());
            let place = place.map(|path| format!("{path}: ")).unwrap_or_default();
            let line = format!("{place}{} {}", word(p, "message"), word(p, "fix"));
            line.trim_end().to_string()
        })
        .collect();
    let said: String = said.join(" | ").chars().take(600).collect();
    Failure {
        subject: (!places.is_empty()).then(|| plain(&places.join(", "))),
        ..coded(
            init_code(code),
            plain(&format!("spillway-project init failed: {said}")),
        )
    }
}

/// A folder for clones of private repositories: closed to other accounts.
pub(crate) fn private_folder(folder: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    #[cfg(unix)]
    std::fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

/// `spillway-project init` in a temporary clone, committed and pushed with the operator's own
/// Git access. The token is not given to Git.
fn adopt(full: &str, version: &str) -> Result<(), Failure> {
    let project =
        programs::find_same_version(programs::PROJECT).map_err(|t| t.of(programs::PROJECT))?;
    release::published(version)?;
    let folder = state_folder()?.join("adopt").join(full.replace('/', "--"));
    if folder.exists() {
        std::fs::remove_dir_all(&folder).map_err(|e| failed(format!("cannot clean up: {e}")))?;
    }
    if let Some(parent) = folder.parent() {
        private_folder(parent).map_err(|e| failed(e.to_string()))?;
    }
    let target = folder
        .to_str()
        .ok_or_else(|| failed("the state folder has an unusual name"))?;
    let url = format!("git@github.com:{full}.git");
    remote_git(
        &["clone", "--quiet", "--depth", "1", "--", &url, target],
        None,
        |why| failed(format!("cannot clone with your Git access: {why}")),
    )?;
    let mut init = Command::new(project);
    programs::quiet(&mut init);
    let output = init
        .args(["init", "--version", version, "--json"])
        .args(["--project-dir", target])
        .current_dir(&folder)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| failed(format!("cannot run spillway-project: {e}")))?;
    if !output.status.success() {
        return Err(init_failure(&output));
    }
    brief::place(full, &folder)?;
    let message = format!("chore: adopt Spillway {version}");
    let signed = identity::options(&folder)?;
    let commit = identity::with(&signed, &["commit", "--quiet", "-m", &message]);
    tool("git", &["add", "--all"], Some(&folder))
        .and_then(|()| tool("git", &commit, Some(&folder)))
        .map_err(|why| failed(format!("cannot commit: {why}")))?;
    remote_git(
        &["push", "--quiet", "origin", "HEAD"],
        Some(&folder),
        |why| {
            let lower = why.to_ascii_lowercase();
            if lower.contains("protected branch") || lower.contains("gh006") {
                coded(
                    "branch_protected",
                    format!(
                        "the default branch is protected. The commit is in {target}: push it to a \
                 branch, merge its pull request, then run the command again"
                    ),
                )
            } else {
                failed(format!("cannot push: {why}"))
            }
        },
    )?;
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

/// The version `spillway-project init` pins.
fn pinned(version: Option<&str>) -> Result<&str, Failure> {
    let version = version.unwrap_or_else(|| spillway_common::version());
    if version.is_empty() || !version.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return Err(usage("--spillway-version takes x.y.z"));
    }
    Ok(version)
}

/// The token, once the account is known to administer the repository.
pub fn administered(full: &str) -> Result<Token, Failure> {
    let token = token()?;
    let repo = github::get(&token, &format!("/repos/{full}")).map_err(failed)?;
    if repo.status == 404 {
        return Err(coded(
            "repository_hidden",
            format!(
                "github.com/{full} does not exist, is not visible to you, or the app has no \
             access to it: give it access, then run the command again"
            ),
        ));
    }
    if repo.status != 200 {
        return Err(failed(repo.why()));
    }
    if repo.body["permissions"]["admin"].as_bool() != Some(true) {
        return Err(coded(
            "repository_not_administered",
            format!(
                "your account has no administration right on {full}: it cannot add a deploy key"
            ),
        ));
    }
    Ok(token)
}

fn adopt_step(
    token: &Token,
    full: &str,
    version: &str,
    report: &mut dyn Report,
) -> Result<(), Failure> {
    if adopted(token, full)? {
        report.note("Spillway is already adopted");
    } else {
        report.note(&format!("adopting Spillway {version}"));
        adopt(full, version)?;
    }
    brief::placed(full)
}

/// The deploy key, and whether GitHub accepts it: `read` is false while it is to be added.
fn key_step(
    environment: &Environment,
    full: &str,
    actor: &Actor,
    report: &mut dyn Report,
) -> Result<PreparedKey, Failure> {
    let mut prepared = prepare(environment, full, false, actor)?;
    if !prepared.read && report.key_added(full, &prepared) {
        prepared = prepare(environment, full, false, actor)?;
    }
    Ok(prepared)
}

/// The name of the project the clone made.
fn clone_step(
    environment: &Environment,
    full: &str,
    actor: &Actor,
    report: &mut dyn Report,
) -> Result<String, Failure> {
    let fail = |p: Problem| of(&environment.name, &p);
    report.note(&format!("cloning on {}", environment.name));
    let args = Map::from_iter([(
        "url".to_string(),
        json!(format!("git@github.com:{full}.git")),
    )]);
    let data = environment
        .long("repo.clone", args, actor, |e| report.progress(e))
        .map_err(fail)?;
    let cloned: Repository = client::typed(data).map_err(fail)?;
    if cloned.key.access.is_some_and(|a| a.write == Some(false)) {
        return Err(coded(
            "key_read_only",
            "the deploy key cannot write: delete it on GitHub, add it again with write access, \
             then run the same command",
        ));
    }
    Ok(cloned.project)
}

/// The project of the clone of `full` on the environment, when its step was run earlier.
fn cloned_project(environment: &Environment, full: &str, actor: &Actor) -> Result<String, Failure> {
    let fail = |p: Problem| of(&environment.name, &p);
    let data = environment
        .read("repo.list", Map::new(), actor)
        .map_err(fail)?;
    let list: RepositoryList = client::typed(data).map_err(fail)?;
    let wanted = format!("github/{full}");
    list.repositories
        .into_iter()
        .find(|r| r.remote.eq_ignore_ascii_case(&wanted))
        .map(|r| r.project)
        .ok_or_else(|| {
            failed(format!(
                "{} has no clone of {full} any more: abandon this deployment and deploy again",
                environment.name
            ))
        })
}

/// What the operator chose to decide later and no workspace starts without. Only to spare an
/// attempt that fails for sure: when GitHub does not tell, the environment does.
fn undecided(full: &str, branch: Option<&str>) -> Vec<String> {
    let text = token().and_then(|token| {
        // The first workspace may be on a branch that is there already, with its own definition.
        let own = proposal::on_branch(&token, full, branch.unwrap_or(FIRST_BRANCH))?;
        match own {
            None => proposal::found(&token, full),
            own => Ok(own),
        }
    });
    text.ok().flatten().map_or(Vec::new(), |t| undecided_in(&t))
}

fn undecided_in(text: &str) -> Vec<String> {
    let Ok(tree) = spillway_project::brief::read_draft(text) else {
        return Vec::new();
    };
    spillway_project::brief::points(&tree)
        .iter()
        .filter(|point| point.key.starts_with("/workspace/"))
        .map(|point| plain(&point.key[1..].replace('/', ".")))
        .collect()
}

/// Why there is no first workspace.
fn say_undecided(fields: &[String], report: &mut dyn Report) {
    report.note(&format!(
        "no workspace is started: still to be decided in the definition: {}",
        fields.join(", ")
    ));
}

fn workspace_step(
    environment: &Environment,
    project: &str,
    branch: Option<&str>,
    actor: &Actor,
    report: &mut dyn Report,
) -> Result<Workspace, Failure> {
    let fail = |p: Problem| of(&environment.name, &p);
    let args = Map::from_iter([
        ("repo".to_string(), json!(project)),
        ("branch".to_string(), json!(branch.unwrap_or(FIRST_BRANCH))),
    ]);
    let data = environment
        .long("workspace.up", args, actor, |e| report.progress(e))
        .map_err(|problem| {
            let mut failure = fail(problem);
            failure.message = format!(
                "the first workspace does not start. {}\nThe rest is done; run the same command \
                 again once it is fixed.",
                failure.message
            );
            failure
        })?;
    client::typed(data).map_err(fail)
}

/// Run the steps of a deployment that are left. Each is read from where it is, so that running
/// it again never does one twice.
pub fn deploy(
    environment: &Environment,
    full: &str,
    branch: Option<&str>,
    version: Option<&str>,
    actor: &Actor,
    report: &mut dyn Report,
) -> Result<Outcome, Failure> {
    full_name(full)?;
    let version = pinned(version)?;
    environment
        .version()
        .map_err(|p| of(&environment.name, &p))?;
    let token = administered(full)?;
    let mut deployment = Deployment {
        repository: full.into(),
        env: environment.name.clone(),
        next: Step::Adopt,
    };
    // What is done is read from where it is, so a step is never trusted to a file alone.
    save(&deployment)?;
    adopt_step(&token, full, version, report)?;

    deployment.next = Step::Key;
    save(&deployment)?;
    let prepared = key_step(environment, full, actor, report)?;
    if !prepared.read {
        return Ok(Outcome::Key(prepared));
    }

    deployment.next = Step::Clone;
    save(&deployment)?;
    let project = clone_step(environment, full, actor, report)?;

    deployment.next = Step::Workspace;
    save(&deployment)?;
    let left = undecided(full, branch);
    let outcome = if left.is_empty() {
        Outcome::Done(workspace_step(
            environment,
            &project,
            branch,
            actor,
            report,
        )?)
    } else {
        say_undecided(&left, report);
        Outcome::Undecided(left)
    };
    deployment.next = Step::Done;
    save(&deployment)?;
    client::refresh(environment, actor);
    Ok(outcome)
}

/// What one step left.
pub struct Stepped {
    /// The same step again when the key is still to be added.
    pub next: Step,
    /// The deploy key to add by hand. With the step `clone`, it is there but cannot write.
    pub key: Option<PreparedKey>,
    /// Once the last step is done, unless it was passed.
    pub workspace: Option<Workspace>,
    /// Why the last step was passed: the fields still to be decided that a workspace needs.
    pub undecided: Vec<String>,
}

/// Run the next step of a deployment that [`begin`] or [`create`] recorded, and that one only.
/// A step that fails leaves the deployment where it was: running this again retries it alone.
pub fn step(
    environment: &Environment,
    full: &str,
    actor: &Actor,
    report: &mut dyn Report,
) -> Result<Stepped, Failure> {
    full_name(full)?;
    let mut deployment = deployments()?
        .remove(&key_of(full, &environment.name))
        .filter(|d| d.next != Step::Done)
        .ok_or_else(|| usage("no deployment of this repository is waiting for a step"))?;
    environment
        .version()
        .map_err(|p| of(&environment.name, &p))?;
    let mut stepped = Stepped {
        next: deployment.next,
        key: None,
        workspace: None,
        undecided: Vec::new(),
    };
    match deployment.next {
        Step::Adopt => {
            let token = administered(full)?;
            adopt_step(&token, full, pinned(None)?, report)?;
            stepped.next = Step::Key;
        }
        Step::Key => {
            administered(full)?;
            let prepared = key_step(environment, full, actor, report)?;
            if prepared.read {
                stepped.next = Step::Clone;
            } else {
                stepped.key = Some(prepared);
            }
        }
        Step::Clone => {
            match clone_step(environment, full, actor, report) {
                Ok(_) => stepped.next = Step::Workspace,
                // To be added again: the operator needs to see it.
                Err(why) if why.code == "key_read_only" => {
                    report.note(&why.message);
                    stepped.key = Some(prepare(environment, full, false, actor)?);
                }
                Err(why) => return Err(why),
            }
        }
        Step::Workspace => {
            let project = cloned_project(environment, full, actor)?;
            stepped.undecided = undecided(full, None);
            if stepped.undecided.is_empty() {
                let started = workspace_step(environment, &project, None, actor, report)?;
                stepped.workspace = Some(started);
            } else {
                say_undecided(&stepped.undecided, report);
            }
            stepped.next = Step::Done;
        }
        Step::Done => unreachable!("filtered above"),
    }
    deployment.next = stepped.next;
    save(&deployment)?;
    if stepped.next == Step::Done {
        client::refresh(environment, actor);
    }
    Ok(stepped)
}

/// An account a repository can be created for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Owner {
    pub account: String,
    pub organization: bool,
}

/// The linked account first, then the others the app is installed on.
pub fn owners() -> Result<Vec<Owner>, Failure> {
    let token = token()?;
    let login = github::login(&token).map_err(failed)?;
    let installations = github::installations(&token).map_err(failed)?;
    let others = installations
        .into_iter()
        .filter(|i| !i.suspended && !i.account.eq_ignore_ascii_case(&login))
        .filter(|i| i.organization && is_name(&i.account))
        .map(|i| Owner {
            account: i.account,
            organization: true,
        })
        .collect::<Vec<_>>();
    let own = Owner {
        account: login,
        organization: false,
    };
    Ok(std::iter::once(own).chain(others).collect())
}

/// A repository the app has access to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Listed {
    pub repository: String,
    pub private: bool,
    /// Whether its default branch has `.spillway/`; `None` when GitHub did not say.
    pub spillway: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Repositories {
    pub repositories: Vec<Listed>,
    /// There is a next page.
    pub more: bool,
    /// False when the app is installed on no account.
    pub installed: bool,
}

/// Repositories of one page: each takes one more call.
const PAGE: usize = 30;

/// A page of the repositories the app has access to, last pushed first. `page` starts at 1.
pub fn repositories(page: u32) -> Result<Repositories, Failure> {
    let token = token()?;
    let installations = github::installations(&token).map_err(failed)?;
    let mut all = github::repositories(&token, &installations).map_err(failed)?;
    all.sort_by_key(|r| {
        let text = |key: &str| r[key].as_str().unwrap_or_default().to_string();
        (std::cmp::Reverse(text("pushed_at")), text("full_name"))
    });
    let start = (page.max(1) as usize - 1).saturating_mul(PAGE);
    let repositories = all
        .iter()
        .skip(start)
        .take(PAGE)
        .filter_map(|repo| {
            let full = repo["full_name"]
                .as_str()
                .filter(|f| full_name(f).is_ok())?;
            Some(Listed {
                repository: full.into(),
                private: repo["private"].as_bool() != Some(false),
                spillway: holds(&token, full, ".spillway").ok(),
            })
        })
        .collect();
    Ok(Repositories {
        repositories,
        more: all.len() > start.saturating_add(PAGE),
        installed: !installations.is_empty(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_folder_follows_the_system() {
        // Absolute on the system that runs the test.
        let base = std::env::temp_dir();
        let only = |wanted: &'static str| {
            let base = base.clone();
            move |name: &str| (name == wanted).then(|| base.clone().into_os_string())
        };
        let found = |windows, name| state_folder_in(windows, only(name)).ok();
        let client = base.join("spillway/client");
        assert_eq!(found(true, "LOCALAPPDATA"), Some(client.clone()));
        assert_eq!(found(true, "HOME"), None);
        assert_eq!(found(false, "XDG_STATE_HOME"), Some(client));
        assert_eq!(
            found(false, "HOME"),
            Some(base.join(".local/state/spillway/client"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_refusal_of_init_keeps_its_code_and_its_place() {
        use std::os::unix::process::ExitStatusExt;
        let of = |stdout: String| {
            let failure = init_failure(&Output {
                status: std::process::ExitStatus::from_raw(1 << 8),
                stdout: stdout.into_bytes(),
                stderr: b"Fetching.\n".to_vec(),
            });
            (failure.code, failure.subject, failure.message)
        };
        let answer = |code: &str, problems: Value| {
            json!({"ok": false, "error": {"code": code, "message": "said.",
                   "details": {"problems": problems}}})
            .to_string()
        };
        let problem = |code: &str, path: &str| json!({"code": code, "path": path, "message": "said.", "fix": "Do it."});
        for (told, code) in [
            ("binary_checksum_mismatch", "binary_checksum_mismatch"),
            ("submodule_present", "submodule_present"),
            ("io_error", "io_error"),
            ("network_error", "release_unreachable"),
            ("release_signature_invalid", "release_signature"),
            ("version_not_installed", "release_no_program"),
            // Nothing the operator can do.
            ("internal", "failed"),
        ] {
            let found = of(answer(told, json!([problem(told, "a\u{1b}/b")])));
            assert_eq!(found.0, code);
            let place = found.1.unwrap();
            assert!(place.starts_with('a') && !place.contains('\u{1b}'));
            assert!(found.2.ends_with("/b: said. Do it."), "{}", found.2);
        }
        // Every file is told, up to a number.
        let many: Vec<_> = ["1", "2", "3", "4", "5"]
            .iter()
            .map(|p| problem("path_conflict", p))
            .collect();
        let found = of(answer("init_failed", json!(many)));
        assert_eq!(found.0, "path_conflict");
        assert_eq!(found.1.as_deref(), Some("1, 2, 3, +2"));
        // No place, a version without the details, no answer at all.
        let found = of(answer(
            "network_error",
            json!([problem("network_error", "")]),
        ));
        assert_eq!(found.1, None);
        let found = of(answer("network_error", Value::Null));
        assert_eq!(found.0, "release_unreachable");
        assert_eq!(found.2, "spillway-project init failed: said.");
        let found = of("no answer".into());
        assert_eq!(found.0, "failed");
        assert_eq!(
            found.2,
            "spillway-project init failed: Fetching. | no answer"
        );
    }

    #[test]
    fn only_what_a_workspace_needs_keeps_it_from_starting() {
        let definition = |rest: &str| {
            format!("schema_version = 1\nlanguages = \"to-be-decided\"\n[project]\nname = \"demo\"\n{rest}")
        };
        let left = |rest: &str| undecided_in(&definition(rest));
        assert!(left("").is_empty());
        assert!(left("[workspace]\nup = [\"true\"]\n").is_empty());
        assert!(left("[tests.unit]\ntool = \"to-be-decided\"\n").is_empty());
        assert_eq!(
            left("[workspace]\nup = \"to-be-decided\"\ndown = \"to-be-decided\"\n").len(),
            2
        );
        assert_eq!(
            left("[workspace.containers.app]\nimage = \"to-be-decided\"\n"),
            ["workspace.containers.app.image"]
        );
        // The environment says what is wrong with it.
        assert!(undecided_in("not = [toml").is_empty());
    }
}
